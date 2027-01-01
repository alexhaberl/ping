//! The engine: one thread that owns all host state.
//!
//! The thread uses no locks on host state. A front end sends a [`Command`] and reads the
//! newest [`Snapshot`].

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arc_swap::ArcSwap;
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};

use crate::backend::{
    Backend, BackendEvent, BackendInfo, SendOutcome, SendRequest, StartError, Timing,
};
use crate::clock::{Clock, SystemClock};
use crate::events::{EVENTS_MAX, Event, EventWriter};
use crate::model::{HostConfig, HostConfigWithoutId, HostId, HostPatch, ResolveMode, Settings};
use crate::packet::{TOKEN_LEN, Token};
use crate::resolver::{Resolved, Resolver};
use crate::scheduler::{DueSend, DueTimeout, Scheduler};
use crate::snapshot::{
    DetailSnapshot, Diag, HostConfigView, RowSnapshot, SEND_DEV_BUCKET_US, SEND_DEV_BUCKETS,
    SPARK_LEN, Snapshot,
};
use crate::state::{self, State};
use crate::stats::HostStats;

/// Longest time that one loop pass waits. A command waits this time at most.
const LOOP_CAP: Duration = Duration::from_millis(10);
/// One pass sends all probes that are due in this time.
const SEND_HORIZON: Duration = Duration::from_millis(1);
/// Time after the timeout in which a reply counts as a late reply.
const LATE_GRACE: Duration = Duration::from_secs(10);
/// An RTT above this value shows a step of the wall clock.
const RTT_MAX_NS: i128 = 60_000_000_000;

/// A request from a front end to the engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Add hosts. The identifiers of the new hosts show in the next snapshot.
    Add(Vec<HostConfigWithoutId>),
    /// Remove hosts.
    Remove(Vec<HostId>),
    /// Change the configuration of hosts.
    Update(Vec<HostId>, HostPatch),
    /// Pause hosts.
    Pause(Vec<HostId>),
    /// Resume hosts.
    Resume(Vec<HostId>),
    /// Pause all hosts.
    PauseAll,
    /// Resume all hosts.
    ResumeAll,
    /// Set the counters of hosts to zero.
    Reset(Vec<HostId>),
    /// Select the host that gets a [`DetailSnapshot`].
    Select(Option<HostId>),
    /// Replace the settings.
    SetSettings(Settings),
    /// Write the events to `events-YYYY-MM-DD.csv` in this directory, if `log.csv` is true.
    /// `None` stops the writing.
    SetEventDir(Option<PathBuf>),
    /// Stop the engine thread.
    Shutdown,
}

/// The data that the engine thread and the [`Engine`] handle share.
struct Shared {
    snapshot: ArcSwap<Snapshot>,
    /// Wall-clock time of the last loop pass in milliseconds since the Unix epoch.
    alive_ms: AtomicU64,
}

/// The handle of a running engine.
pub struct Engine {
    thread: Option<JoinHandle<()>>,
    commands: Sender<Command>,
    deferred_cleanup: Receiver<()>,
    shared: Arc<Shared>,
    info: BackendInfo,
}

impl Engine {
    /// Starts the engine thread with the backend of the operating system.
    ///
    /// `repaint` runs on the engine thread after each publish of a snapshot.
    pub fn start(
        settings: Settings,
        hosts: Vec<HostConfigWithoutId>,
        repaint: Box<dyn Fn() + Send>,
    ) -> Result<Engine, StartError> {
        Self::start_with_event_dir(settings, hosts, None, repaint)
    }

    /// Starts with an optional event directory and all hosts in the first published snapshot.
    /// The engine configures logging before any host can change state.
    pub fn start_with_event_dir(
        settings: Settings,
        hosts: Vec<HostConfigWithoutId>,
        event_dir: Option<PathBuf>,
        repaint: Box<dyn Fn() + Send>,
    ) -> Result<Engine, StartError> {
        #[cfg(target_os = "linux")]
        let backend = crate::backend::linux::LinuxBackend::open(rand::random())?;
        #[cfg(windows)]
        let backend = crate::backend::windows::WindowsBackend::open()?;
        #[cfg(target_os = "macos")]
        let backend = crate::backend::macos::MacBackend::open(rand::random())?;
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        {
            Self::launch(backend, SystemClock, settings, hosts, event_dir, repaint)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        {
            let _ = (settings, hosts, event_dir, repaint, SystemClock);
            Err(StartError::Socket(
                "this operating system has no backend".to_owned(),
            ))
        }
    }

    /// Starts the engine thread with the given backend and clock.
    pub fn start_with<B: Backend, C: Clock>(
        backend: B,
        clock: C,
        settings: Settings,
        hosts: Vec<HostConfigWithoutId>,
        repaint: Box<dyn Fn() + Send>,
    ) -> Result<Engine, StartError> {
        Self::launch(backend, clock, settings, hosts, None, repaint)
    }

    fn launch<B: Backend, C: Clock>(
        backend: B,
        clock: C,
        settings: Settings,
        hosts: Vec<HostConfigWithoutId>,
        event_dir: Option<PathBuf>,
        repaint: Box<dyn Fn() + Send>,
    ) -> Result<Engine, StartError> {
        let resolver = Resolver::new(
            Duration::from_secs(settings.resolve.refresh_s.into()),
            Duration::from_secs(settings.resolve.retry_s.into()),
        )
        .map_err(|err| StartError::Thread(err.to_string()))?;
        let (commands, receiver) = unbounded();
        let (cleanup_ready, deferred_cleanup) = bounded(1);
        let info = backend.info();
        let mut core = Core::new(backend, clock, resolver, settings, receiver, repaint);
        let shared = core.shared.clone();
        if event_dir.is_some() {
            // Queue both commands before the worker can publish an empty snapshot.
            // Directory setup and loading the hosts stay off the GUI thread.
            // We still own the receiver in `core`.
            let _ = commands.send(Command::SetEventDir(event_dir));
            let _ = commands.send(Command::Add(hosts));
        } else {
            core.add_hosts(hosts);
        }
        let thread = thread::Builder::new()
            .name("engine".to_owned())
            .spawn(move || {
                while core.step() {}
                if core.backend.defer_cleanup() {
                    let backend = {
                        // Drop the rest of the core, including the CSV writer, before
                        // releasing the front end to exit.
                        let finished = core;
                        finished.backend
                    };
                    let _ = cleanup_ready.send(());
                    drop(backend);
                }
            })
            .map_err(|err| StartError::Thread(err.to_string()))?;
        Ok(Engine {
            thread: Some(thread),
            commands,
            deferred_cleanup,
            shared,
            info,
        })
    }

    /// Sends a command to the engine. The engine reads it in 10 ms or less.
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Returns the newest snapshot. The call does not wait for the engine.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.shared.snapshot.load_full()
    }

    /// Returns what the backend uses, for the status bar.
    pub fn backend_info(&self) -> BackendInfo {
        self.info.clone()
    }

    /// Returns the time since the last pass of the engine loop.
    ///
    /// The loop does a pass at each 10 ms or less. A larger value shows a fault in the
    /// engine. The engine publishes no snapshot if nothing changed, so the age of the
    /// snapshot does not show this.
    pub fn loop_age(&self) -> Duration {
        let alive =
            UNIX_EPOCH + Duration::from_millis(self.shared.alive_ms.load(Ordering::Relaxed));
        SystemTime::now()
            .duration_since(alive)
            .unwrap_or(Duration::ZERO)
    }

    /// Stops the engine and waits for its event log to be flushed. On Windows,
    /// outstanding ICMP requests may still be cleaned up on the engine thread.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = self.commands.send(Command::Shutdown);
            if self.deferred_cleanup.recv().is_err() {
                let _ = thread.join();
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The result of the forward lookup of a host.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Resolve {
    Pending,
    Ok,
    Failed(Arc<str>),
}

struct Host {
    config: HostConfig,
    target: Arc<str>,
    label: Option<Arc<str>>,
    epoch: u32,
    stats: HostStats,
    addr: Option<IpAddr>,
    resolve: Resolve,
    rev_name: Option<Arc<str>>,
    /// The result of `state::is_down` after the last completed probe.
    down: bool,
    state: State,
    state_since_ms: u64,
    /// The cause of the last lost probe.
    loss_reason: Option<Arc<str>>,
    /// Time of the last completed probe, or of the add, reset, or resume.
    last_result_at: Instant,
    /// Time of the next forward lookup: after `retry_s` for a failed lookup, after
    /// `refresh_s` in the mode `continuous`. `None` for an address and while a lookup runs.
    next_resolve: Option<Instant>,
    dirty: bool,
}

impl Host {
    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.into())
    }

    fn timeout(&self) -> Duration {
        Duration::from_millis(self.config.timeout_ms.into())
    }

    /// Reports whether the last result is too old. This shows a fault in the engine.
    fn is_stale(&self, now: Instant) -> bool {
        !self.config.paused
            && self.addr.is_some()
            && now.saturating_duration_since(self.last_result_at)
                > self.interval() * 3 + self.timeout()
    }
}

/// An echo request that waits for its reply, or for the end of the time for late replies.
struct Probe {
    host: HostId,
    epoch: u32,
    sent_ns: u64,
    deadline: Instant,
    /// The payload has a full token.
    has_token: bool,
    /// The timeout came. A reply is a late reply.
    timed_out: bool,
}

/// The newest state changes, and the writer of the events file.
struct EventLog {
    recent: VecDeque<Event>,
    seq: u64,
    published: Arc<Vec<Event>>,
    dirty: bool,
    dir: Option<PathBuf>,
    writer: Option<EventWriter>,
}

impl EventLog {
    /// Starts or stops the writer of the events file.
    fn configure(&mut self, dir: Option<PathBuf>, enabled: bool) {
        let wanted = dir.filter(|_| enabled);
        if wanted == self.dir && (self.writer.is_some() == wanted.is_some()) {
            return;
        }
        // Dropping the old writer writes its queued events first.
        self.writer = None;
        self.dir = wanted.clone();
        if let Some(dir) = wanted {
            match EventWriter::start(&dir) {
                Ok(writer) => self.writer = Some(writer),
                Err(err) => tracing::error!(error = %err, "The events writer did not start"),
            }
        }
    }

    fn push(&mut self, mut event: Event) {
        self.seq += 1;
        event.seq = self.seq;
        if let Some(writer) = &self.writer {
            writer.write(&event);
        }
        if self.recent.len() == EVENTS_MAX {
            self.recent.pop_front();
        }
        self.recent.push_back(event);
        self.dirty = true;
    }
}

fn system_time(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

/// Computes the state of `host` again and records an event if it changed.
fn refresh_state(
    host: &mut Host,
    settings: &Settings,
    now: Instant,
    wall_ms: u64,
    events: &mut EventLog,
) {
    let inputs = state::Inputs {
        paused: host.config.paused,
        unresolved: matches!(host.resolve, Resolve::Failed(_)),
        stale: host.is_stale(now),
        completed: host.stats.completed() > 0,
        down: host.down,
        loss_pct: host.stats.loss_pct(settings.state.loss_window),
        avg10_us: host.stats.avg10_us(),
    };
    let new = state::evaluate(&inputs, &settings.state);
    host.dirty = true;
    if new == host.state {
        return;
    }
    let old = std::mem::replace(&mut host.state, new);
    host.state_since_ms = wall_ms;
    events.push(Event {
        seq: 0,
        time: system_time(wall_ms),
        id: host.config.id,
        target: host.target.clone(),
        from: old,
        to: new,
        reason: reason(host),
    });
}

/// Returns the detail text for the state of `host`.
fn reason(host: &Host) -> Option<Arc<str>> {
    match host.state {
        State::Down => host.loss_reason.clone(),
        State::Unresolved => match &host.resolve {
            Resolve::Failed(text) => Some(text.clone()),
            _ => None,
        },
        State::Stale => Some("no result from the engine".into()),
        _ => None,
    }
}

fn fill_row(row: &mut RowSnapshot, host: &Host, loss_window: u32) {
    let stats = &host.stats;
    row.id = host.config.id;
    row.target = host.target.clone();
    row.label = host.label.clone();
    row.addr = host.addr;
    row.rev_name = host.rev_name.clone();
    row.state = host.state;
    row.state_since = system_time(host.state_since_ms);
    row.reason = reason(host);
    row.last_rtt_us = stats.last_rtt_us;
    row.avg10_us = stats.avg10_us();
    row.min_us = stats.min_us;
    row.max_us = stats.max_us;
    row.avg_us = stats.avg_us();
    row.jitter_us = stats.jitter_us();
    row.loss_pct = stats.loss_pct(loss_window);
    row.sent = stats.sent;
    row.received = stats.received;
    row.lost = stats.lost;
    row.late = stats.late;
    row.reply_ttl = stats.reply_ttl;
    let recent = stats.recent(SPARK_LEN);
    let count = stats.history().len().min(SPARK_LEN);
    row.spark = [None; SPARK_LEN];
    for (cell, sample) in row.spark[SPARK_LEN - count..].iter_mut().zip(recent) {
        *cell = sample.rtt_us;
    }
    row.spark_len = count as u8;
    row.config = HostConfigView {
        interval_ms: host.config.interval_ms,
        timeout_ms: host.config.timeout_ms,
        payload_len: host.config.payload_len,
        ttl: host.config.ttl,
        dont_fragment: host.config.dont_fragment,
        paused: host.config.paused,
        family: host.config.family,
    };
}

fn empty_row(id: HostId) -> RowSnapshot {
    RowSnapshot {
        id,
        target: "".into(),
        label: None,
        addr: None,
        rev_name: None,
        state: State::Pending,
        state_since: UNIX_EPOCH,
        reason: None,
        last_rtt_us: None,
        avg10_us: None,
        min_us: None,
        max_us: None,
        avg_us: None,
        jitter_us: None,
        loss_pct: None,
        sent: 0,
        received: 0,
        lost: 0,
        late: 0,
        reply_ttl: None,
        spark: [None; SPARK_LEN],
        spark_len: 0,
        config: HostConfigView {
            interval_ms: 0,
            timeout_ms: 0,
            payload_len: 0,
            ttl: 0,
            dont_fragment: false,
            paused: false,
            family: crate::model::Family::Any,
        },
        last_result_age_ms: 0,
    }
}

/// How a probe ended.
enum Outcome {
    Reply { rtt_us: u32, ttl: Option<u8> },
    Lost(Arc<str>),
}

/// The state of the engine thread. `step` does one pass of the main loop.
struct Core<B: Backend, C: Clock> {
    backend: B,
    clock: C,
    resolver: Resolver,
    settings: Settings,
    commands: Receiver<Command>,
    shared: Arc<Shared>,
    repaint: Box<dyn Fn() + Send>,
    info: BackendInfo,

    hosts: HashMap<HostId, Host>,
    /// The hosts in the order in which they were added.
    order: Vec<HostId>,
    next_id: u64,
    scheduler: Scheduler,
    probes: HashMap<(IpAddr, u16), Probe>,
    /// The last sequence number for each address.
    seqs: HashMap<IpAddr, u16>,
    nonce: u32,
    events: EventLog,
    /// The directory of the events files, also while `log.csv` is false.
    event_dir: Option<PathBuf>,
    selected: Option<HostId>,

    rows: Vec<RowSnapshot>,
    /// The set or the order of the rows changed.
    rebuild_rows: bool,
    changed: bool,
    snapshot_seq: u64,
    next_publish: Instant,
    last_publish: Instant,
    diag: Diag,
    sends: u64,
    replies: u64,

    no_reply: Arc<str>,
    backend_events: Vec<BackendEvent>,
    due_sends: Vec<DueSend>,
    retry_sends: Vec<DueSend>,
    due_timeouts: Vec<DueTimeout>,
    resolved: Vec<Resolved>,
}

impl<B: Backend, C: Clock> Core<B, C> {
    fn new(
        backend: B,
        clock: C,
        resolver: Resolver,
        settings: Settings,
        commands: Receiver<Command>,
        repaint: Box<dyn Fn() + Send>,
    ) -> Self {
        let now = clock.now();
        let shared = Arc::new(Shared {
            snapshot: ArcSwap::from_pointee(Snapshot::empty()),
            alive_ms: AtomicU64::new(clock.realtime_ms()),
        });
        Self {
            info: backend.info(),
            backend,
            clock,
            resolver,
            settings,
            commands,
            shared,
            repaint,
            hosts: HashMap::new(),
            order: Vec::new(),
            next_id: 1,
            scheduler: Scheduler::new(),
            probes: HashMap::new(),
            seqs: HashMap::new(),
            nonce: rand::random(),
            events: EventLog {
                recent: VecDeque::new(),
                seq: 0,
                published: Arc::new(Vec::new()),
                dirty: false,
                dir: None,
                writer: None,
            },
            event_dir: None,
            selected: None,
            rows: Vec::new(),
            rebuild_rows: false,
            changed: true,
            snapshot_seq: 0,
            next_publish: now,
            last_publish: now,
            diag: Diag::default(),
            sends: 0,
            replies: 0,
            no_reply: "no reply".into(),
            backend_events: Vec::new(),
            due_sends: Vec::new(),
            retry_sends: Vec::new(),
            due_timeouts: Vec::new(),
            resolved: Vec::new(),
        }
    }

    /// Does one pass of the main loop. Returns false after [`Command::Shutdown`].
    fn step(&mut self) -> bool {
        let now = self.clock.now();
        let mut deadline = (now + LOOP_CAP).min(self.next_publish);
        if let Some(at) = self.scheduler.next_send() {
            deadline = deadline.min(at);
        }
        if let Some(at) = self.scheduler.next_timeout() {
            deadline = deadline.min(at);
        }
        let timeout = if self.retry_sends.is_empty() {
            deadline.saturating_duration_since(now)
        } else {
            Duration::ZERO
        };
        let mut events = std::mem::take(&mut self.backend_events);
        self.backend.wait(timeout, &mut events);

        let now = self.clock.now();
        let wall_ms = self.clock.realtime_ms();
        self.shared.alive_ms.store(wall_ms, Ordering::Relaxed);

        for event in events.drain(..) {
            self.on_event(event, now, wall_ms);
        }
        self.backend_events = events;

        let mut timeouts = std::mem::take(&mut self.due_timeouts);
        self.scheduler.due_timeouts(now, &mut timeouts);
        for timeout in timeouts.drain(..) {
            self.on_timeout(timeout, now, wall_ms);
        }
        self.due_timeouts = timeouts;

        let mut sends = std::mem::take(&mut self.due_sends);
        sends.append(&mut self.retry_sends);
        let hosts = &self.hosts;
        self.scheduler.due_sends(
            now,
            SEND_HORIZON,
            |id| {
                let host = hosts.get(&id)?;
                (!host.config.paused).then(|| (host.epoch, host.interval()))
            },
            &mut sends,
        );
        for send in sends.drain(..) {
            self.send_probe(send, now, wall_ms);
        }
        self.due_sends = sends;
        self.diag.skipped += self.scheduler.take_skipped();

        let mut resolved = std::mem::take(&mut self.resolved);
        self.resolver.poll(now, &mut resolved);
        for result in resolved.drain(..) {
            self.on_resolved(result, now, wall_ms);
        }
        self.resolved = resolved;

        while let Ok(command) = self.commands.try_recv() {
            if command == Command::Shutdown {
                return false;
            }
            self.on_command(command, now, wall_ms);
        }

        if now >= self.next_publish {
            self.publish(now, wall_ms);
        }
        true
    }

    fn on_event(&mut self, event: BackendEvent, now: Instant, wall_ms: u64) {
        match event {
            BackendEvent::Reply {
                src,
                seq,
                token,
                ttl,
                timing,
                ..
            } => {
                let key = (src, seq);
                // A reply from an address that is not a target has no probe.
                let Some(probe) = self.probes.get(&key) else {
                    self.diag.foreign += 1;
                    self.changed = true;
                    return;
                };
                if probe.has_token {
                    let expected = (self.nonce, probe.host, probe.epoch);
                    let ok = token.is_some_and(|t| (t.nonce, t.host, t.epoch) == expected);
                    if !ok {
                        self.diag.foreign += 1;
                        self.changed = true;
                        return;
                    }
                }
                let Some(probe) = self.probes.remove(&key) else {
                    return;
                };
                if !probe.timed_out {
                    self.diag.active -= 1;
                }
                // The host is gone, or it has a new epoch after a pause, an edit, or a reset.
                let Some(host) = self.hosts.get_mut(&probe.host) else {
                    return;
                };
                if host.epoch != probe.epoch {
                    return;
                }
                if probe.timed_out {
                    host.stats.record_late();
                    host.dirty = true;
                    self.changed = true;
                    return;
                }
                let rtt_us = match timing {
                    Timing::Rtt(us) => us,
                    Timing::ReceivedAt(at_ns) => {
                        let rtt_ns = i128::from(at_ns) - i128::from(probe.sent_ns);
                        if !(0..=RTT_MAX_NS).contains(&rtt_ns) {
                            self.diag.clock_step += 1;
                            self.changed = true;
                            return;
                        }
                        (rtt_ns / 1000) as u32
                    }
                };
                self.replies += 1;
                self.complete(probe.host, Outcome::Reply { rtt_us, ttl }, now, wall_ms);
            }
            BackendEvent::Error {
                dst,
                seq,
                from,
                text,
            } => {
                let key = (dst, seq);
                let Some(probe) = self.probes.get_mut(&key) else {
                    return;
                };
                if probe.timed_out {
                    return;
                }
                // The probe stays for the time for late replies, as after a timeout.
                probe.timed_out = true;
                probe.deadline = now + LATE_GRACE;
                let (id, epoch, deadline) = (probe.host, probe.epoch, probe.deadline);
                self.retain_for_late_reply();
                self.scheduler.add_timeout(deadline, dst, seq);
                if self.hosts.get(&id).is_none_or(|host| host.epoch != epoch) {
                    return;
                }
                let reason: Arc<str> = match from {
                    Some(from) => format!("{text} from {from}").into(),
                    None => text,
                };
                self.complete(id, Outcome::Lost(reason), now, wall_ms);
            }
        }
    }

    fn retain_for_late_reply(&mut self) {
        self.diag.active -= 1;
        let retained = self.probes.len() as u32 - self.diag.active;
        self.diag.peak_retained = self.diag.peak_retained.max(retained);
    }

    fn on_timeout(&mut self, due: DueTimeout, now: Instant, wall_ms: u64) {
        let key = (due.addr, due.seq);
        let Some(probe) = self.probes.get_mut(&key) else {
            return;
        };
        if probe.deadline != due.deadline {
            return;
        }
        if probe.timed_out {
            // The time for late replies is over.
            self.probes.remove(&key);
            self.changed = true;
            return;
        }
        probe.timed_out = true;
        probe.deadline = due.deadline + LATE_GRACE;
        let (id, epoch, deadline) = (probe.host, probe.epoch, probe.deadline);
        self.retain_for_late_reply();
        self.scheduler.add_timeout(deadline, due.addr, due.seq);
        if self.hosts.get(&id).is_none_or(|host| host.epoch != epoch) {
            return;
        }
        let reason = self.no_reply.clone();
        self.complete(id, Outcome::Lost(reason), now, wall_ms);
    }

    /// Records the result of a probe and computes the state of the host again.
    fn complete(&mut self, id: HostId, outcome: Outcome, now: Instant, wall_ms: u64) {
        let Some(host) = self.hosts.get_mut(&id) else {
            return;
        };
        match outcome {
            Outcome::Reply { rtt_us, ttl } => host.stats.record_reply(rtt_us, wall_ms, ttl),
            Outcome::Lost(reason) => {
                // Only an ICMP error or a send error is a `last_error`.
                let error = (!Arc::ptr_eq(&reason, &self.no_reply)).then(|| reason.clone());
                host.stats.record_lost(wall_ms, error);
                host.loss_reason = Some(reason);
            }
        }
        host.down = state::is_down(
            host.down,
            host.stats.consecutive_lost,
            host.stats.consecutive_ok,
            &self.settings.state,
        );
        host.last_result_at = now;
        refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
        self.changed = true;
    }

    fn send_probe(&mut self, due: DueSend, now: Instant, wall_ms: u64) {
        let Some(host) = self.hosts.get_mut(&due.id) else {
            return;
        };
        if host.epoch != due.epoch || host.config.paused {
            return;
        }
        let Some(addr) = host.addr else {
            if let Resolve::Failed(text) = &host.resolve
                && self.settings.resolve.unresolved_counts_as_lost
            {
                let reason = text.clone();
                self.complete(due.id, Outcome::Lost(reason), now, wall_ms);
            }
            return;
        };

        // Use the next sequence number of this address that has no outstanding probe.
        let counter = self.seqs.entry(addr).or_insert(0);
        let mut seq = counter.wrapping_add(1);
        let mut tries = 0u32;
        while self.probes.contains_key(&(addr, seq)) && tries < 64 {
            seq = seq.wrapping_add(1);
            tries += 1;
        }
        *counter = seq;

        let request = SendRequest {
            addr,
            seq,
            token: Token {
                nonce: self.nonce,
                host: due.id,
                epoch: due.epoch,
                sent_ns: 0,
            },
            payload_len: host.config.payload_len,
            ttl: host.config.ttl,
            dont_fragment: host.config.dont_fragment,
            receive_window: host.timeout() + LATE_GRACE,
        };
        let deadline = now + host.timeout();
        match self.backend.send(&request) {
            SendOutcome::Sent { sent_ns } => {
                host.stats.record_sent();
                host.dirty = true;
                self.changed = true;
                self.sends += 1;
                let dev = if now >= due.planned {
                    now - due.planned
                } else {
                    due.planned - now
                };
                let bucket = (dev.as_micros() as u64 / SEND_DEV_BUCKET_US) as usize;
                self.diag.send_dev[bucket.min(SEND_DEV_BUCKETS - 1)] += 1;
                // An old probe with this key had 64 newer probes. Its reply is not expected.
                let previous = self.probes.insert(
                    (addr, seq),
                    Probe {
                        host: due.id,
                        epoch: due.epoch,
                        sent_ns,
                        deadline,
                        has_token: usize::from(host.config.payload_len) >= TOKEN_LEN,
                        timed_out: false,
                    },
                );
                if previous.is_none_or(|probe| probe.timed_out) {
                    self.diag.active += 1;
                    self.diag.peak_active = self.diag.peak_active.max(self.diag.active);
                }
                self.scheduler.add_timeout(deadline, addr, seq);
            }
            SendOutcome::Again => {
                self.diag.send_again += 1;
                self.retry_sends.push(due);
            }
            SendOutcome::Failed(reason) => {
                self.diag.send_errors += 1;
                host.stats.record_sent();
                self.sends += 1;
                self.complete(due.id, Outcome::Lost(reason), now, wall_ms);
            }
        }
    }

    fn on_resolved(&mut self, result: Resolved, now: Instant, wall_ms: u64) {
        match result {
            Resolved::Forward { id, result } => {
                let result = result.and_then(|addr| {
                    if crate::target::is_link_local(&addr) {
                        return Err(format!(
                            "The name resolves to the link-local address {addr}. {}",
                            crate::target::LINK_LOCAL_TEXT
                        )
                        .into());
                    }
                    match self.info.unavailable(&addr) {
                        Some(cause) => Err(cause),
                        None => Ok(addr),
                    }
                });
                let Some(host) = self.hosts.get_mut(&id) else {
                    return;
                };
                let refresh = Duration::from_secs(self.settings.resolve.refresh_s.into());
                let retry = Duration::from_secs(self.settings.resolve.retry_s.into());
                let continuous = self.settings.resolve.mode == ResolveMode::Continuous;
                match result {
                    Ok(addr) => {
                        let first = host.addr.is_none();
                        if let Some(old) = host.addr.filter(|old| *old != addr) {
                            // The counters stay. The next probe goes to the new address.
                            self.events.push(Event {
                                seq: 0,
                                time: system_time(wall_ms),
                                id,
                                target: host.target.clone(),
                                from: host.state,
                                to: host.state,
                                reason: Some(
                                    format!("Address changed from {old} to {addr}").into(),
                                ),
                            });
                            host.rev_name = None;
                            host.dirty = true;
                        }
                        host.addr = Some(addr);
                        host.resolve = Resolve::Ok;
                        host.next_resolve = continuous.then(|| now + refresh);
                        if first {
                            // Send the first probe now, not at the next planned time.
                            host.epoch += 1;
                            host.last_result_at = now;
                            if !host.config.paused {
                                self.scheduler.add(now, id, host.epoch);
                            }
                        }
                        if self.settings.resolve.reverse {
                            self.resolver.reverse(now, addr);
                        }
                    }
                    Err(text) if host.addr.is_some() && host.resolve == Resolve::Ok => {
                        // A lookup again failed. The host keeps its address and its probes,
                        // so that a short fault of DNS does not hide the state of the host.
                        tracing::info!(target = %host.target, error = %text, "The lookup again failed. The host keeps its address.");
                        host.next_resolve = Some(now + retry);
                    }
                    Err(text) => {
                        host.addr = None;
                        host.resolve = Resolve::Failed(text);
                        host.next_resolve = Some(now + retry);
                    }
                }
                refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
                self.changed = true;
            }
            Resolved::Reverse { addr, name } => {
                for host in self.hosts.values_mut() {
                    if host.addr == Some(addr) && host.rev_name != name {
                        host.rev_name = name.clone();
                        host.dirty = true;
                        self.changed = true;
                    }
                }
            }
        }
    }

    /// Adds hosts and plans their first probes, spread over the interval.
    fn add_hosts(&mut self, configs: Vec<HostConfigWithoutId>) {
        let now = self.clock.now();
        let wall_ms = self.clock.realtime_ms();
        self.hosts.reserve(configs.len());
        self.order.reserve(configs.len());
        let mut batch = Vec::with_capacity(configs.len());
        for config in configs {
            if let Err(err) = config.validate() {
                tracing::warn!(target = %config.target, error = %err, "The host was not added");
                continue;
            }
            let id = HostId(self.next_id);
            self.next_id += 1;
            let config = config.with_id(id);
            let mut host = Host {
                target: config.target.as_str().into(),
                label: config.label.as_deref().map(Arc::from),
                config,
                epoch: 0,
                stats: HostStats::new(),
                addr: None,
                resolve: Resolve::Pending,
                rev_name: None,
                down: false,
                state: State::Pending,
                state_since_ms: wall_ms,
                loss_reason: None,
                last_result_at: now,
                next_resolve: None,
                dirty: true,
            };
            if host.config.paused {
                host.state = State::Paused;
            }
            batch.push((id, host.epoch, host.interval()));
            self.hosts.insert(id, host);
            self.order.push(id);
            self.start_resolve(id, now, wall_ms);
        }
        self.scheduler.add_batch(now, &batch);
        self.rebuild_rows = true;
        self.changed = true;
    }

    /// Sets the address of a host from its target, or asks the resolver for it.
    fn start_resolve(&mut self, id: HostId, now: Instant, wall_ms: u64) {
        let Some(host) = self.hosts.get_mut(&id) else {
            return;
        };
        host.rev_name = None;
        // An address needs no lookup. The host can send in this loop pass.
        if let Ok(addr) = host.config.target.parse::<IpAddr>() {
            match self.info.unavailable(&addr) {
                Some(cause) => {
                    host.addr = None;
                    host.resolve = Resolve::Failed(cause);
                }
                None => {
                    host.addr = Some(addr);
                    host.resolve = Resolve::Ok;
                    if self.settings.resolve.reverse {
                        self.resolver.reverse(now, addr);
                    }
                }
            }
            refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
            return;
        }
        host.addr = None;
        host.resolve = Resolve::Pending;
        host.next_resolve = None;
        self.resolver
            .resolve(now, id, &host.config.target, host.config.family);
        refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
    }

    fn all_ids(&self) -> Vec<HostId> {
        self.order.clone()
    }

    /// Gives each host of `ids` a new epoch and plans its next probe, spread over the
    /// interval. The old plan entries and the outstanding probes of the host are not valid
    /// after this call.
    fn restart(&mut self, ids: &[HostId], now: Instant) {
        let mut batch = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(host) = self.hosts.get_mut(id) else {
                continue;
            };
            host.epoch += 1;
            host.last_result_at = now;
            host.dirty = true;
            if !host.config.paused {
                batch.push((*id, host.epoch, host.interval()));
            }
        }
        self.scheduler.add_batch(now, &batch);
        self.changed = true;
    }

    fn set_paused(&mut self, ids: &[HostId], paused: bool, now: Instant, wall_ms: u64) {
        let ids: Vec<HostId> = ids
            .iter()
            .copied()
            .filter(|id| {
                self.hosts
                    .get(id)
                    .is_some_and(|host| host.config.paused != paused)
            })
            .collect();
        for id in &ids {
            if let Some(host) = self.hosts.get_mut(id) {
                host.config.paused = paused;
            }
        }
        self.restart(&ids, now);
        for id in &ids {
            if let Some(host) = self.hosts.get_mut(id) {
                refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
            }
        }
    }

    fn on_command(&mut self, command: Command, now: Instant, wall_ms: u64) {
        match command {
            Command::Add(configs) => self.add_hosts(configs),
            Command::Remove(ids) => {
                for id in &ids {
                    self.hosts.remove(id);
                }
                self.order.retain(|id| self.hosts.contains_key(id));
                if self
                    .selected
                    .is_some_and(|id| !self.hosts.contains_key(&id))
                {
                    self.selected = None;
                }
                self.rebuild_rows = true;
                self.changed = true;
            }
            Command::Update(ids, patch) => {
                for id in &ids {
                    let Some(host) = self.hosts.get_mut(id) else {
                        continue;
                    };
                    let old = host.config.clone();
                    if let Err(err) = patch.apply(&mut host.config) {
                        tracing::warn!(host = %id, error = %err, "The host was not changed");
                        continue;
                    }
                    host.label = host.config.label.as_deref().map(Arc::from);
                    let new_target =
                        old.target != host.config.target || old.family != host.config.family;
                    if new_target {
                        host.target = host.config.target.as_str().into();
                        host.stats.reset();
                        host.down = false;
                        host.loss_reason = None;
                        self.start_resolve(*id, now, wall_ms);
                    }
                }
                self.restart(&ids, now);
                for id in &ids {
                    if let Some(host) = self.hosts.get_mut(id) {
                        refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
                    }
                }
            }
            Command::Pause(ids) => self.set_paused(&ids, true, now, wall_ms),
            Command::Resume(ids) => self.set_paused(&ids, false, now, wall_ms),
            Command::PauseAll => self.set_paused(&self.all_ids(), true, now, wall_ms),
            Command::ResumeAll => self.set_paused(&self.all_ids(), false, now, wall_ms),
            Command::Reset(ids) => {
                for id in &ids {
                    if let Some(host) = self.hosts.get_mut(id) {
                        host.stats.reset();
                        host.down = false;
                        host.loss_reason = None;
                    }
                }
                self.restart(&ids, now);
                for id in &ids {
                    if let Some(host) = self.hosts.get_mut(id) {
                        refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
                    }
                }
            }
            Command::Select(id) => {
                self.selected = id.filter(|id| self.hosts.contains_key(id));
                self.changed = true;
            }
            Command::SetSettings(settings) => {
                if let Err(err) = settings.validate() {
                    tracing::warn!(error = %err, "The settings were not changed");
                    return;
                }
                self.resolver.set_times(
                    Duration::from_secs(settings.resolve.refresh_s.into()),
                    Duration::from_secs(settings.resolve.retry_s.into()),
                );
                self.settings = settings;
                // The mode changes the plan of the lookups of the names with an address.
                let continuous = self.settings.resolve.mode == ResolveMode::Continuous;
                let refresh = Duration::from_secs(self.settings.resolve.refresh_s.into());
                for host in self.hosts.values_mut() {
                    let is_name = host.config.target.parse::<IpAddr>().is_err();
                    if is_name && host.resolve == Resolve::Ok {
                        host.next_resolve = continuous.then(|| now + refresh);
                    }
                }
                let dir = self.events.dir.clone().or_else(|| self.event_dir.clone());
                self.events.configure(dir, self.settings.log.csv);
                for host in self.hosts.values_mut() {
                    host.down = state::is_down(
                        host.down,
                        host.stats.consecutive_lost,
                        host.stats.consecutive_ok,
                        &self.settings.state,
                    );
                    refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
                }
                self.changed = true;
            }
            Command::SetEventDir(dir) => {
                self.event_dir = dir.clone();
                self.events.configure(dir, self.settings.log.csv);
            }
            Command::Shutdown => {}
        }
    }

    /// Publishes a snapshot if something changed since the last one.
    /// Starts the forward lookups that are due. The publish calls it, at 4 Hz.
    fn resolve_due(&mut self, now: Instant) {
        let due: Vec<HostId> = self
            .hosts
            .iter()
            .filter(|(_, host)| host.next_resolve.is_some_and(|at| at <= now))
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            if let Some(host) = self.hosts.get_mut(&id) {
                host.next_resolve = None;
                self.resolver
                    .resolve(now, id, &host.config.target, host.config.family);
            }
        }
    }

    fn publish(&mut self, now: Instant, wall_ms: u64) {
        self.next_publish = now + Duration::from_millis(self.settings.ui.publish_ms().into());
        self.resolve_due(now);

        for host in self.hosts.values_mut() {
            if host.is_stale(now) != (host.state == State::Stale) {
                refresh_state(host, &self.settings, now, wall_ms, &mut self.events);
                self.changed = true;
            }
        }
        if !self.changed {
            return;
        }

        let loss_window = self.settings.state.loss_window;
        if self.rebuild_rows {
            self.rows.clear();
            self.rows.extend(self.order.iter().map(|id| empty_row(*id)));
        }
        let mut counts = [0u32; State::COUNT];
        let mut detail_dirty = self.rebuild_rows;
        for (row, id) in self.rows.iter_mut().zip(&self.order) {
            let Some(host) = self.hosts.get_mut(id) else {
                continue;
            };
            if host.dirty || self.rebuild_rows {
                fill_row(row, host, loss_window);
                host.dirty = false;
                detail_dirty |= self.selected == Some(*id);
            }
            row.last_result_age_ms = now
                .saturating_duration_since(host.last_result_at)
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            counts[host.state.index()] += 1;
        }
        self.rebuild_rows = false;

        let previous = self.shared.snapshot.load();
        let detail = match self.selected {
            None => None,
            Some(id) => match &previous.detail {
                Some(detail) if detail.id == id && !detail_dirty => Some(detail.clone()),
                _ => self.hosts.get(&id).map(|host| DetailSnapshot {
                    id,
                    history: host
                        .stats
                        .history()
                        .map(|sample| (sample.at(), sample.rtt_us))
                        .collect(),
                }),
            },
        };

        if self.events.dirty {
            self.events.published = Arc::new(self.events.recent.iter().cloned().collect());
            self.events.dirty = false;
        }

        let elapsed = now
            .saturating_duration_since(self.last_publish)
            .as_secs_f32();
        if elapsed > 0.0 {
            self.diag.sends_per_s = self.sends as f32 / elapsed;
            self.diag.replies_per_s = self.replies as f32 / elapsed;
        }
        self.sends = 0;
        self.replies = 0;
        self.last_publish = now;
        self.diag.outstanding = self.probes.len() as u32;

        self.snapshot_seq += 1;
        self.shared.snapshot.store(Arc::new(Snapshot {
            seq: self.snapshot_seq,
            taken_at: system_time(wall_ms),
            rows: self.rows.clone(),
            detail,
            counts,
            diag: self.diag,
            events: self.events.published.clone(),
        }));
        self.changed = false;
        (self.repaint)();
    }
}

#[cfg(test)]
mod tests;
