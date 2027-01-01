# pingtool - implementation plan

pingtool is a GUI tool that monitors many hosts with ICMP echo.
This document is the full specification for the first implementation.
You can start a new repository from this document alone.

The name `pingtool` is a placeholder. Change it in the first commit if necessary.

## 1. Goals and scope

### 1.1 Goals

- Monitor 2000 hosts at a 1 s interval on one machine, with a responsive GUI.
- Show the state of each host with a text, a shape, and a color.
- Measure the round-trip time (RTT) with sub-millisecond resolution on Linux and macOS.
- Run on Linux (x86_64 and aarch64), Windows (x86_64) and macOS (Apple silicon and Intel) with the same GUI and engine code.
- Ship one binary per platform with no runtime to install.

### 1.2 In scope

- ICMP echo for IPv4 and IPv6.
- Hostnames, IP addresses, IPv4 ranges, and CIDR prefixes as targets.
- Per-host settings: interval, timeout, payload size, TTL, and the DF flag.
- Statistics, a state per host, an event log, an RTT graph for one host, host-list import and export.
- A headless CLI for tests and for servers.

### 1.3 Out of scope

- SNMP, traceroute, port scans, and launchers for telnet, RDP, FTP, or a browser.
- Alert delivery (mail, webhooks, sound).
- Multi-user or client-server operation.

## 2. Architecture

### 2.1 Overview

```
 GUI thread (eframe)                       engine thread
+----------------------+   Command    +-------------------------------+
| table, panels,       | -----------> | command queue (crossbeam)     |
| dialogs              |              |                               |
|                      |              | scheduler: min-heap of        |
| reads Arc<Snapshot>  |  ArcSwap     |   next send and timeouts      |
| at each frame        | <----------- | host table: config + stats    |
+----------------------+   publish    | backend: ICMP sockets         |
          ^                 4 Hz      +---------------+---------------+
          |  request_repaint()                ^       |
          +-----------------------------------+       | Resolve
                                                      v
                                       resolver pool: 16 threads
                                       getaddrinfo, getnameinfo, cache
                                                      |
                                       event writer thread (CSV file)
```

Rules:

- One engine thread owns all host state. It uses no locks on that state.
- The GUI never receives one message per ping. It reads the newest snapshot.
- The engine publishes a new snapshot every 250 ms, and only when something changed.
  After it publishes, it calls a repaint callback. The GUI sleeps between snapshots.
- No async runtime. The engine uses nonblocking sockets and `ppoll`.
- `pingtool-core` has no GUI dependency. The CLI and the GUI use the same engine.

### 2.2 Workspace layout

```
pingtool/
  Cargo.toml                  workspace, shared profile settings
  .cargo/config.toml          per-target rustflags (section 9)
  crates/
    pingtool-core/
      src/lib.rs              public API: Engine, Command, Snapshot
      src/model.rs            HostId, HostConfig, HostPatch, Settings
      src/target.rs           parse targets: address, name, range, CIDR
      src/packet.rs           build and parse ICMP and ICMPv6 echo
      src/backend/mod.rs      trait Backend, BackendEvent
      src/backend/linux.rs    datagram and raw sockets, ppoll, recvmsg
      src/backend/macos.rs    Darwin ICMP sockets and poll
      src/backend/unix.rs     shared Linux and Darwin packet I/O
      src/backend/windows.rs  IcmpSendEcho2Ex (milestone M5)
      src/scheduler.rs        min-heap, epochs
      src/stats.rs            counters, ring buffer, jitter, loss window
      src/state.rs            state machine (section 5)
      src/resolver.rs         thread pool, cache
      src/snapshot.rs         RowSnapshot, DetailSnapshot
      src/events.rs           state-change events, CSV writer
      src/hostfile.rs         import and export of host lists
      src/config.rs           settings.toml, hosts.csv, paths
    pingtool-gui/
      src/main.rs             eframe start, window icon, single instance not needed
      src/app.rs              App: owns Engine handle, view state
      src/semantics.rs        state registry: label, shape, colors (section 6)
      src/table.rs            virtual host table, sort, filter, selection
      src/summary.rs          summary bar
      src/detail.rs           detail panel with egui_plot
      src/dialogs.rs          add hosts, edit hosts, settings, privilege error
      src/eventlog.rs         event panel
      src/filepicker.rs       file picker for import and export
    pingtool-cli/
      src/main.rs             headless run and bench commands
  tests/
    netns/                    shell scripts for loss and delay tests
  docs/
```

### 2.3 Dependencies

Use the newest release of each crate when you create the repository.
`Cargo.lock` pins the versions.
`eframe`, `egui`, `egui_extras`, and `egui_plot` must come from one release line.

| Crate | Used in | Purpose |
|---|---|---|
| `eframe`, `egui`, `egui_extras`, `egui_plot` | gui | Window, widgets, virtual table, RTT plot |
| `socket2` | core | Socket creation and socket options |
| `libc` | core (Linux and macOS) | `poll`, `ppoll`, `recvmsg`, control messages, `clock_gettime` |
| `windows-sys` | core (Windows) | `IcmpCreateFile`, `IcmpSendEcho2Ex`, `SleepEx` |
| `crossbeam-channel` | core | Command queue and resolver queues |
| `arc-swap` | core | Snapshot hand-over without a lock |
| `dns-lookup` | core | `getaddrinfo` and `getnameinfo` on Linux, macOS and Windows |
| `ipnet` | core | CIDR parse and expansion |
| `serde`, `toml`, `csv` | core | Settings and host lists |
| `directories` | core | Platform paths for configuration and data |
| `rand` | core | Session nonce, ICMP identifier for raw sockets |
| `thiserror` | core | Error types |
| `anyhow`, `clap` | cli, gui | Errors at the top level, CLI arguments |
| `tracing`, `tracing-subscriber` | all | Diagnostic log to stderr |
| `rfd` with the `xdg-portal` feature | gui | File dialogs without a GTK link |

Do not add `tokio`, `pnet`, `surge-ping`, or a per-host ping crate.
The engine needs one socket per address family, not one task per host.

## 3. Data model

### 3.1 Identifiers

`HostId` is a `u64` from a counter in the engine. The engine never uses an ID again.
The GUI keys selection and view state by `HostId`.

### 3.2 HostConfig

| Field | Type | Default | Limits |
|---|---|---|---|
| `id` | `HostId` | from engine | |
| `target` | `String` | | the text the user typed, after trim |
| `label` | `Option<String>` | none | free text, shown in its own column |
| `interval_ms` | `u32` | 1000 | 100 to 3 600 000 |
| `timeout_ms` | `u32` | 1000 | 50 to 30 000 |
| `payload_len` | `u16` | 32 | 0 to 65 000 (IPv4 maximum is 65 507 minus the header) |
| `ttl` | `u8` | 64 | 1 to 255 |
| `dont_fragment` | `bool` | false | IPv4 only, ignored for IPv6 |
| `paused` | `bool` | false | |
| `family` | `Any`, `V4`, `V6` | `Any` | which address a name resolves to, `Any` prefers IPv4 |

`HostPatch` has the same fields as `Option<T>`, for edits of many hosts at once.

### 3.3 HostStats

| Field | Meaning |
|---|---|
| `addr` | Resolved address, or none |
| `resolve` | `Pending`, `Ok`, or `Failed(String)` |
| `rev_name` | Reverse DNS name, or none |
| `sent`, `received`, `lost`, `late` | Counters since the last reset |
| `consecutive_lost`, `consecutive_ok` | Counters for the state machine |
| `last_rtt_us` | Last RTT in microseconds |
| `min_us`, `max_us`, `sum_us` | For minimum, maximum, and average since reset |
| `jitter_us` | RFC 3550 estimator: `J += (abs(D) - J) / 16`, `D` is the difference of two consecutive RTTs |
| `history` | Ring buffer of the last 600 probe results, `Option<u32>` RTT in microseconds, `None` is lost |
| `last_reply_at` | Wall-clock time of the last reply |
| `last_result_at` | Monotonic time of the last completed probe |
| `last_error` | Last ICMP error, for example "Destination host unreachable from 192.0.2.1" |
| `state`, `state_since` | Current state and the wall-clock time of the last state change |

A completed probe is a reply or a timeout. An outstanding probe does not count.

Derived values:

- Average 10: the mean of the successful RTTs in the last 10 completed probes. If none succeeded, show "-".
- Loss window: lost probes divided by completed probes in the last `loss_window` probes (default 100), in percent.
- A late reply arrives after its timeout. It increments `late` and does not change `lost`.

### 3.4 Settings

Global settings in `settings.toml`:

| Key | Default | Meaning |
|---|---|---|
| `defaults.*` | as in 3.2 | Values for new hosts |
| `state.down_after` | 3 | Consecutive lost probes until `DOWN` |
| `state.up_after` | 1 | Consecutive replies until a `DOWN` host leaves `DOWN` |
| `state.loss_warn_pct` | 5.0 | Loss window at or above this value gives `DEGRADED` |
| `state.rtt_warn_ms` | 0 | Average 10 at or above this value gives `DEGRADED`, 0 turns the check off |
| `state.loss_window` | 100 | Size of the loss window in probes |
| `resolve.mode` | `once` | `once` or `continuous` |
| `resolve.refresh_s` | 300 | Re-resolve interval for `continuous` |
| `resolve.retry_s` | 30 | Retry interval after a failed resolve |
| `resolve.reverse` | true | Get reverse names for the name column |
| `resolve.unresolved_counts_as_lost` | false | Count a failed resolve as a lost probe |
| `ui.update_rate` | auto | Snapshots and redraws each second: `auto`, `1`, `2`, or `4`. `auto` is 1 in a farglass session (`XDG_SESSION_DESKTOP=farglass` or `XDG_SESSION_TYPE=web`), else 4. The snapshot interval `publish_ms` is 1000 divided by the rate. Replaces `ui.publish_ms` of 0.2.0, which is ignored. |
| `ui.columns` | see 7.3 | Visible columns and their order |
| `ui.column_widths` | empty | Column widths in points that the user set, by column key |
| `ui.zoom` | 1.0 | GUI zoom factor |
| `ui.theme` | `system` | `system`, `light`, or `dark` |
| `ui.detail_pinned` | false | Keep the detail panel open without a selection |
| `ui.spark_scale_ms` | 0 | Top of the "Last 30" scale for all hosts, 0 to 60000. 0 gives each host its own scale |
| `ui.density` | `normal` | Row height: `compact` 20, `normal` 23, `comfortable` 27 points |
| `log.csv` | true | Write state-change events to a CSV file |

## 4. Engine

### 4.1 Public API of pingtool-core

```rust
pub struct Engine { /* JoinHandle, Sender<Command>, Arc<ArcSwap<Snapshot>> */ }

impl Engine {
    /// Starts the engine thread. `repaint` runs after each publish.
    pub fn start(settings: Settings, hosts: Vec<HostConfig>,
                 repaint: Box<dyn Fn() + Send>) -> Result<Engine, StartError>;
    pub fn send(&self, cmd: Command);
    pub fn snapshot(&self) -> Arc<Snapshot>;
    pub fn backend_info(&self) -> BackendInfo;   // mode, for the status bar
    pub fn shutdown(self);                         // joins the thread
}

pub enum Command {
    Add(Vec<HostConfigWithoutId>),   // reply: new IDs show in the next snapshot
    Remove(Vec<HostId>),
    Update(Vec<HostId>, HostPatch),
    Pause(Vec<HostId>), Resume(Vec<HostId>),
    PauseAll, ResumeAll,
    Reset(Vec<HostId>),
    Select(Option<HostId>),          // which host gets a DetailSnapshot
    SetSettings(Settings),
    Shutdown,
}
```

`StartError` names the cause and the fix, so that the GUI can show it (section 8.1).

### 4.2 Main loop

The loop is the same on all platforms. Only the backend changes.

```
loop {
    deadline = min(scheduler.next_send(), scheduler.next_timeout(),
                   next_publish, now + 10 ms)
    backend.wait(deadline, &mut events)        // ppoll on Linux, poll on macOS, SleepEx on Windows
    for ev in events  { apply reply or ICMP error to the host }
    for t in scheduler.due_timeouts(now) { mark probe lost }
    for h in scheduler.due_sends(now + 1 ms) { backend.send(probe for h) }
    drain resolver results
    drain commands
    if now >= next_publish && changed { publish snapshot, call repaint }
}
```

The 10 ms cap lets the loop see commands and resolver results without a wake-up handle.
At 2000 hosts and 1 s, the loop runs about 2000 times per second because of the sends.

### 4.3 Scheduler

- A `BinaryHeap<Reverse<(Instant, HostId, epoch)>>` holds the next send of each host.
- A second heap holds the timeout of each outstanding probe.
- Each host has an `epoch: u32`. Pause, edit, reset, and remove increment it.
  The scheduler drops a heap entry if its epoch is old. It does not search the heap.
- Spread the start times: the host at position *i* of *N* starts at `now + i * interval / N`.
  A new batch of hosts gets the same spread over its own interval.
- The next send is `previous planned send + interval`, not `now + interval`.
  If the engine is late by more than one interval, it skips the missed sends and counts them in `diag.skipped`.
- Send all probes due within the next 1 ms in one pass.

### 4.4 Probe matching

Each probe has a key `(IpAddr, seq: u16)`.
The engine keeps one sequence counter per address, so two hosts with the same address do not collide.
An outstanding probe lives in a `HashMap<(IpAddr, u16), Probe>`.
`Probe` holds `HostId`, epoch, send time, and deadline.

The payload starts with a token, if the payload has space for it:

| Offset | Size | Content |
|---|---|---|
| 0 | 4 | Magic `b"PTL1"` |
| 4 | 4 | Session nonce, random at engine start |
| 8 | 8 | `HostId` |
| 16 | 4 | Epoch |
| 20 | 8 | Send time, `CLOCK_REALTIME` in nanoseconds |
| 28 | rest | Byte pattern `0x00, 0x01, ... 0xFF, 0x00, ...` |

- If `payload_len` is 28 or more, the engine checks magic, nonce, `HostId`, and epoch. A mismatch drops the reply and increments `diag.foreign`.
- If `payload_len` is less than 28, the engine matches by `(IpAddr, seq)` only. It truncates the token to `payload_len` bytes.
- A reply from a different source address than the target does not match. It increments `diag.foreign`.
- The engine drops a reply for a probe with an old epoch, without a count.

### 4.5 Linux backend

Socket selection at start, for each address family:

1. Try `socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP)`, the unprivileged ping socket.
   The kernel permits it if the group of the process is in `net.ipv4.ping_group_range`.
   The same sysctl controls `AF_INET6` with `IPPROTO_ICMPV6`.
2. If the result is `EACCES` or `EPERM`, try `SOCK_RAW`. This needs `CAP_NET_RAW`.
3. If both fail, return `StartError::NoIcmpPermission`.
   If only IPv6 fails, continue with IPv4 and show IPv6 hosts as `UNRESOLVED` with the reason.

Socket options:

| Option | Value | Purpose |
|---|---|---|
| `O_NONBLOCK` | on | The loop waits in `ppoll` |
| `SO_RCVBUF` | 4 MiB | Reply bursts do not overflow the kernel queue |
| `SO_SNDBUF` | 1 MiB | |
| `SO_TIMESTAMPNS` | on | Kernel receive time in a control message |
| `IP_RECVTTL` / `IPV6_RECVHOPLIMIT` | on | TTL of the reply |
| `IP_RECVERR` / `IPV6_RECVERR` | on | ICMP errors on the error queue (datagram sockets) |
| `IP_TTL` / `IPV6_UNICAST_HOPS` | per socket | See socket groups below |
| `IP_MTU_DISCOVER` | `IP_PMTUDISC_DO` if DF, else `IP_PMTUDISC_DONT` | DF flag |

Socket groups: TTL and DF are socket options.
The backend keeps one socket for each `(family, ttl, dont_fragment)` combination that a host uses.
Most installations use one or two sockets.
Close a socket when no host uses its combination.

Send:

- Build the echo request in a reused buffer. Type 8 for IPv4, type 128 for IPv6.
- Datagram socket: the kernel replaces the identifier with the local port. Set the identifier to 0.
- Raw IPv4 socket: set the identifier to a random `u16` from engine start, and compute the checksum.
- IPv6: the kernel computes the checksum on both socket types.
- Write the send time from `clock_gettime(CLOCK_REALTIME)` into the token and into the `Probe`, directly before `sendto`.
- If `sendto` fails with `EAGAIN`, retry in the next loop pass. Count it in `diag.send_again`.
  If it fails with `ENETUNREACH` or `EHOSTUNREACH`, complete the probe as lost with that reason.

Receive:

- Use `recvmsg` in a loop until `EAGAIN`. Use `recvmmsg` with a batch of 64 if profiling shows a need.
- Datagram IPv4 and all IPv6: the buffer starts with the ICMP header.
- Raw IPv4: the buffer starts with the IP header. Skip `IHL * 4` bytes. Read the TTL from the header.
  A raw socket receives all ICMP traffic of the host. Drop echo replies with a different identifier.
- RTT = kernel receive time (`SCM_TIMESTAMPNS`) minus send time.
  If the RTT is negative or larger than 60 s, the wall clock jumped. Drop the sample and count `diag.clock_step`.
- Read the error queue (`MSG_ERRQUEUE`) when `ppoll` reports `POLLERR`.
  `sock_extended_err` with origin `SO_EE_ORIGIN_ICMP` or `SO_EE_ORIGIN_ICMP6` gives type, code, and the sender address.
  The data part holds the original echo request. Read the sequence number from it and complete the probe as lost with the error text.
- Raw IPv4: types 3 (destination unreachable) and 11 (time exceeded) carry the original IP header and 8 bytes of ICMP. Match the same way.

Error texts use the names that `ping` uses:

- "Destination Host Unreachable"
- "Destination Net Unreachable"
- "Destination Port Unreachable"
- "Frag needed and DF set"
- "Packet filtered"
- "Time to live exceeded"

### 4.6 Windows backend (milestone M5)

The Windows backend uses the ICMP Helper API with a standard user account.

- Create one handle with `IcmpCreateFile` and one with `Icmp6CreateFile`.
- Send with `IcmpSendEcho2Ex` and `Icmp6SendEcho2`, with an APC routine and no event.
  `IP_OPTION_INFORMATION` carries the TTL and `IP_FLAG_DF`.
- Each request owns its payload and an aligned reply buffer sized for the larger reply
  header, the payload, an ICMP error header, and the I/O status block. The callback queues
  the request ID, and the engine thread collects the result from the pending request map.
- The API runs the APC only during an alertable wait on the calling thread.
  `Backend::wait` uses `SleepEx(ms, TRUE)`, so sends and APCs run on the engine thread.
- Parse replies with `IcmpParseReplies` and `Icmp6ParseReplies`. Convert Windows ICMP statuses to the shared error messages where the API supplies enough detail.
- The API reports RTT in whole milliseconds and exposes the reply TTL for IPv4. Display a zero RTT as `<1` and a missing IPv6 reply hop limit as `-`.
- The shared engine records the user-configured timeout. A native request stays open through the late-reply window, and its final `IP_REQ_TIMED_OUT` adds no second result.
- At shutdown, the front end waits for the event log to finish writing. If ICMP requests are still pending, the issuing engine thread retains their buffers and handles for cleanup while the front end closes.
- Test 2000 outstanding requests early in M5. If the API limits them, send in batches and report the measured limit.

### 4.6.1 macOS backend (milestone M8)

- Open one nonblocking `SOCK_DGRAM` ICMP socket per available address family without elevated rights.
- Darwin can deliver one packet to multiple sockets. Use one identifier per engine and check it on replies and quoted errors. Keep the existing address, sequence and payload checks in the engine.
- The engine serializes sends. Change TTL, IPv6 hop limit and IPv4 `IP_DONTFRAG` on the family socket only when a value changes.
- Read the IPv4 header and TTL from the packet. IPv6 supplies ICMPv6 directly with the hop limit in ancillary data. Use the Darwin `SCM_TIMESTAMP` timeval for receive time when available.
- Keep the existing timeout and ten-second late-reply window. Track peak active probes and peak retained records separately. Neither counts open OS handles.

### 4.7 Resolver

- A pool of 16 threads receives jobs from a channel: `Forward(HostId, name, family)` and `Reverse(IpAddr)`.
- A job returns its result to the engine through a second channel.
- Cache forward results for `resolve.refresh_s`, and reverse results for one hour. Cache failures for `resolve.retry_s`.
- A target that is an IP address literal skips the forward lookup.
- With `continuous`, the engine re-resolves after `refresh_s`. If the address changed, the engine writes an event, keeps the counters, and uses the new address for the next probe.
- A host with a failed resolve sends no probes. It gets the state `UNRESOLVED`. It counts a lost probe at each interval only if `unresolved_counts_as_lost` is true.

### 4.8 Snapshot

```rust
pub struct Snapshot {
    pub seq: u64,                    // increments at each publish
    pub taken_at: SystemTime,
    pub rows: Vec<RowSnapshot>,      // order of addition
    pub detail: Option<DetailSnapshot>,
    pub counts: [u32; State::COUNT], // for the summary bar
    pub diag: Diag,                  // sends/s, replies/s, foreign, skipped, clock_step
    pub events: Vec<Event>,          // new since the last snapshot
}

pub struct RowSnapshot {
    pub id: HostId, pub target: Arc<str>, pub label: Option<Arc<str>>,
    pub addr: Option<IpAddr>, pub rev_name: Option<Arc<str>>,
    pub state: State, pub state_since: SystemTime, pub reason: Option<Arc<str>>,
    pub last_rtt_us: Option<u32>, pub avg10_us: Option<u32>,
    pub min_us: Option<u32>, pub max_us: Option<u32>, pub avg_us: Option<u32>,
    pub jitter_us: Option<u32>, pub loss_pct: Option<f32>,
    pub sent: u64, pub received: u64, pub lost: u64, pub late: u64,
    pub reply_ttl: Option<u8>,
    pub spark: [Option<u32>; 30],    // last 30 results, for the sparkline
    pub config: HostConfigView,      // interval, timeout, size, ttl, df, paused
    pub last_result_age_ms: u32,
}

pub struct DetailSnapshot { pub id: HostId, pub history: Vec<(SystemTime, Option<u32>)> }
```

Strings are `Arc<str>`, so a snapshot of 2000 rows copies pointers, not text.
The engine keeps the previous `Vec<RowSnapshot>` and changes only the rows with a dirty flag.

### 4.9 Events

An event is a state change or an address change:
`{ time: SystemTime, id, target, from: State, to: State, reason }`.

- The GUI shows the newest 1000 events.
- If `log.csv` is true, a writer thread appends each event to `events-YYYY-MM-DD.csv` in the data directory.
- The GUI queues the event directory before the initial hosts so that the writer receives their first state changes.
- Timestamps in the file are RFC 3339 with the UTC offset, for example `2026-11-26T14:03:11.204+01:00`.

## 5. States

### 5.1 State machine

| State | Condition |
|---|---|
| `PAUSED` | `config.paused` is true. Has priority over all other states. |
| `UNRESOLVED` | The forward lookup failed. |
| `PENDING` | The host has an address but no completed probe since add or reset. |
| `DOWN` | `consecutive_lost >= down_after`. |
| `DEGRADED` | Not `DOWN`, and loss window `>= loss_warn_pct`, or average 10 `>= rtt_warn_ms` with `rtt_warn_ms > 0`. |
| `UP` | All other cases with a completed probe. |
| `STALE` | The host is not paused, and `last_result_age_ms > 3 * interval + timeout`. This shows a fault in the engine or the backend. |

Hysteresis: a `DOWN` host leaves `DOWN` after `up_after` consecutive replies.

The GUI adds one more check.
If the snapshot is older than 4 snapshot intervals (`4 * publish_ms`), the GUI shows a banner "Engine not updating - data age *n* s".
It then draws all rows with the `STALE` style.

### 5.2 Reason text

`reason` gives the detail for `DOWN`, `UNRESOLVED`, and `STALE`:

- "no reply" for timeouts.
- The ICMP error text and the sender address, for example "Destination Host Unreachable from 192.0.2.1".
- The resolver error, for example "Name or service not known".

## 6. Interface semantics

The criticality class is C2 operational.
A misread state causes a late reaction to an outage or a wrong ticket. It does not change a system.

### 6.1 State registry

`pingtool-gui/src/semantics.rs` is the only place that maps a state to its look.
No other module uses a color literal for a state.

| State | Label | Shape | Light theme | Dark theme |
|---|---|---|---|---|
| `UP` | UP | Filled circle | `#007A5A` | `#3DD6A3` |
| `DEGRADED` | DEGRADED | Filled triangle | `#B36B00` | `#F2B13A` |
| `DOWN` | DOWN | Filled square | `#C0392B` | `#FF6B5E` |
| `UNRESOLVED` | UNRESOLVED | Square outline with "?" | `#7B3FA0` | `#C79BEA` |
| `PENDING` | PENDING | Circle outline | `#6B7280` | `#9CA3AF` |
| `PAUSED` | PAUSED | Two vertical bars | `#6B7280` | `#9CA3AF` |
| `STALE` | STALE | Clock outline, row hatched | `#6B7280` | `#9CA3AF` |

Rules:

- Draw the shapes with `egui::Painter`. Do not depend on icon glyphs in a font.
- The state cell always shows the shape and the label.
- `PENDING`, `PAUSED`, `STALE`, and `UNRESOLVED` never use the `UP` color.
- The `DOWN` and `DEGRADED` colors are only for states. Selection, links, and buttons use the egui accent color.
- The table stays readable in grayscale, because the shape and the label carry the state.
- Only a `DOWN` row has a background tint: the `DOWN` color, faint. Its loss and lost values use the `DOWN` color.
- A `DEGRADED` row shows only the value at or above its threshold in the `DEGRADED` color: the loss, the Avg 10, or both.
- A loss, lost, or late value of 0 uses the muted text color.
- A row that changed its state gets a faint background in the color of the new state. It fades out in 2 s and does not flash. A change from `PENDING`, and a pause or a resume, get no highlight.

### 6.2 Numbers and time

- Column headers give the unit: "RTT (ms)", "Loss (%)".
- RTT format: under 10 ms two decimals, under 100 ms one decimal, else no decimals. Windows backend: whole milliseconds.
- A missing value is "-", never 0.
- "State since" shows a relative age ("4 min") and the absolute local time with the UTC offset in the tooltip.
- The tooltip of the state cell shows the thresholds: "DOWN after 3 lost, DEGRADED at loss >= 5 %".

### 6.3 Consequential actions

- "Remove *n* hosts" needs no dialog. A bar shows "Removed *n* hosts - Undo" for 10 s.
  Undo adds the hosts again with the same configuration and new counters.
- "Remove all hosts" shows the count in the menu item text.
- Pause shows `PAUSED` at once. The next snapshot shows the state that the engine applied.

## 7. GUI

### 7.1 Window layout

```
+--------------------------------------------------------------------------------+
| File  View  Hosts  Help                                                        |
+--------------------------------------------------------------------------------+
| [add target: name, IP, range, CIDR________] [Add]   [Pause all] [Resume all]   |
| Summary: ■ DOWN 3  ▲ DEGRADED 7  ● UP 1984  ? UNRESOLVED 1  ○ PENDING 5        |
|          ‖ PAUSED 0  ◷ STALE 0                    Filter: [text____] [x]       |
+----------------------------------------------------------------+---------------+
| State      Target          IP            RTT  Avg10 Loss  Spark | Detail        |
| ■ DOWN     sw01.cyb...     192.0.2.11      -     -  100.0 ▁▁▁▁ | sw01          |
| ▲ DEGRADED fw01.cyb...     192.0.2.1    12.4  14.1    6.0 ▃▅▃▇ | 192.0.2.11    |
| ● UP       192.0.2.20      192.0.2.20   0.42  0.40    0.0 ▁▁▁▁ | [RTT plot]    |
| ...   (virtual rows, only visible rows are drawn)              | min/avg/max   |
+----------------------------------------------------------------+---------------+
| Events (collapsible): 14:03:11 sw01 UP -> DOWN no reply ...                    |
+--------------------------------------------------------------------------------+
| ICMP datagram socket | 2000 hosts | 2001 sent/s | data age 0.2 s | foreign 0   |
+--------------------------------------------------------------------------------+
```

- Top panel: it is always visible. It has three rows:
  1. The add field, Add, Add hosts..., and at the right end Remove DOWN hosts (*n*), Pause all, Resume all, and Settings....
  2. The summary bar.
  3. The filter field with a magnifier and a clear button (×) in the field, the toggle button Freeze order, and at the right end the counts of shown and selected hosts.
- Each button of the top panel has a tooltip.
- Center: the host table.
- Right panel: detail of the selected host, 320 points wide at the start, resizable. It shows only when a host is selected, or when the user pinned it (`ui.detail_pinned`).
- Bottom panel: event log. It starts collapsed: one line with the count and the last alarm. Open, it is resizable.
- Status bar: backend mode, host count, send rate, data age, diagnostic counters.

### 7.2 Summary bar

- One item per state, in the order of the registry, with shape, label, and count.
- An item with count 0 is drawn dim but stays in its position.
- A click on an item filters the table to that state. A second click clears the filter.
- The `DOWN` item is first and has a frame when its count is not 0.
- The active filter item has a frame and a faint fill in the color of its state.

### 7.3 Table

Use `egui_extras::TableBuilder` with `body.rows(row_height, n, ...)`.
That call draws only the visible rows.

Columns, in default order. The ones with "yes" are visible by default:

| Column | Default | Sort key |
|---|---|---|
| State | yes | severity: DOWN, STALE, UNRESOLVED, DEGRADED, PENDING, UP, PAUSED |
| Target | yes | natural order of the text |
| Target / IP | no | natural order of the target |
| Label | no | text |
| IP | yes | numeric address |
| Name (reverse DNS) | no | text |
| RTT (ms) | yes | number, missing last |
| Avg 10 (ms) | yes | number |
| Min, Max, Avg (ms) | no | number |
| Jitter (ms) | no | number |
| Loss (%) | yes | number |
| Sent, Received, Lost | yes | number |
| Late | no | number |
| Sparkline | yes | not sortable |
| State since | yes | time |
| Reason | yes | text |
| Interval, Timeout (ms) | no | number |
| Size (bytes), TTL, DF | no | number |
| Reply TTL | no | number |

Layout:

- Headers are centered. Numbers are right-aligned in the monospace font. IP addresses are left-aligned in the monospace font. Text is left-aligned. "State since" is centered.
- The row height comes from `ui.density` (section 3.4).
- The State column has a fixed width: the shape and the longest label of the registry. It does not change with the state.
- Reason is the remainder column. The table has no horizontal scroll bar.
- The other columns start with a fit: the header with the sort triangle, or the widest value, plus padding. Name columns fit the longest name, up to 240 points. Number columns fit a template, for example "00000".
- The GUI measures the fit only when the columns or the number of hosts change. New values never change a width.
- If the columns do not fit the window, the name columns without a user width get smaller, down to 100 points.
- A width that the user drags is kept in `ui.column_widths`. "Fit column" and "Fit all columns" in the header menu remove the user width. A double click on a column border fits the column to the visible rows.
- A cut text ends with "…". Its tooltip shows all of the text.
- "Target / IP" shows an IP target once. For a name, the tooltip shows the address.

Sort and filter:

- The view holds `Vec<usize>`, indices into `snapshot.rows`.
- Rebuild it only when `snapshot.seq`, the sort column, or the filter changes.
- Use a stable sort, with `HostId` as the last key. Equal rows do not change position.
- The filter matches target, label, IP, and name, case-insensitive. A state filter from the summary bar combines with it.
- An option "Freeze order" stops re-sorts until the user turns it off. The values still update.

Selection:

- The view holds a `HashSet<HostId>` and an anchor for shift-click.
- Click selects one row. Ctrl-click toggles a row. Shift-click selects the range in the current view order.
- Ctrl+A selects all visible rows after the filter.
- The selection survives sorts, filters, and new snapshots, because it uses `HostId`.

Sparkline: draw the 30 values of `spark` with the painter as vertical bars, the newest at the right.

- A reply is a bar in the muted spark color of the theme, not the `UP` color.
- A lost probe is a bar in the `DOWN` color at full height.
- A position without a result is empty above a faint base line.
- The scale tops at the next value of 1, 2, 5, 10, 20, 50, ... (in units of 0.1 ms) at or above the largest RTT. So it changes only when the largest RTT crosses a step.
- `ui.spark_scale_ms` above 0 gives all hosts the same scale, for a comparison between hosts. A larger RTT is cut at the top.
- The tooltip shows the probe under the pointer ("Probe 28 of 30: 0.42 ms" or "lost") and the scale.

Context menu on a row:

- A right click opens it at once. It does not change the selection, so the detail panel does not open.
- On a selected row it acts on the selection. On a row that is not selected it acts on that host only.
- Its first line names the hosts: the target, or "*n* selected hosts".
- Items: Pause, Resume, Reset counters, Edit settings..., Copy target, Copy IP, Remove.
- The menu has only actions for rows. Actions for many hosts are in the top panel and the Hosts menu.

"Remove DOWN hosts (*n*)", in the top panel and the Hosts menu, removes all hosts in the state `DOWN`, also hosts that are not selected or not shown.
It is disabled when no host is `DOWN` or when the data is old. The undo bar of 6.3 follows.
"Remove all *n* hosts" is only in the Hosts menu, because it removes everything.

Keys:

- Space toggles pause.
- The Delete key removes the selected hosts.
- Enter opens the edit dialog.
- Ctrl+F puts the focus on the filter.
- Up, Down, Page Up, Page Down, Home, and End select another row in the order of the view, and scroll it into view. With Shift, they extend the selection from the anchor.
- Ctrl+plus and Ctrl+minus change the zoom.

### 7.4 Detail panel

- A title bar with Pin and Close. Close clears the selection and removes the pin.
- Buttons for the shown host only: Pause or Resume, Reset counters, Copy IP, Remove. Each tooltip names the host. Remove shows the undo bar of 6.3.
- "Recent state changes": the last 10 events of the host, the newest first, with time, old state, arrow, and new state. The tooltip shows the full time and the reason.

- Shows target, label, address, reverse name, state with reason, all counters, and the configuration.
- `egui_plot::Plot` with the RTT history of up to 600 probes. Lost probes are markers at the top in the `DOWN` color.
- When the selection changes, the GUI sends `Command::Select`. With many selected hosts, the panel shows the first one.

Event panel:

- Columns: Time (HH:MM:SS, the full time with the UTC offset in the tooltip), Host, From, an arrow drawn with the painter, To, Reason.
- The newest event is the first row. So the panel needs no auto-scroll.
- A change to `DOWN`, `UNRESOLVED`, or `STALE` shows the host in strong text. Other changes show the reason in weak text.
- Filters: "Selected hosts only", and the new state.
- Copy puts the shown events on the clipboard as tab-separated text with a header line.
- The title shows the count and the newest change to `DOWN`, `UNRESOLVED`, or `STALE`. It shows also when the panel is collapsed.

### 7.5 Dialogs

All modal dialogs use one component (`dialog.rs`, ADR-013):
- Frame: the `raised` surface, a 1 px border, a corner radius of 7, and a small shadow. The application behind it is dimmed.
- Header, 38 points: a drawn neutral icon, the title, and a close button at the right: a filled square, as the close button of the window frame, on a 28 x 24 point area with a flat fill on hover.
- Body: it scrolls when the window is too low. The header and the footer stay visible.
- Footer: the secondary actions on the left, then **Cancel**, and the primary action at the right with the accent fill. The primary action is disabled until the input is valid.
- Close: Esc, ×, and a click outside close a clean dialog. A dialog with unsaved changes stays open on them, and the footer shows "Unsaved changes" with **Discard**, **Keep editing**, and **Save**. **Cancel** discards the changes without a question. The privilege error dialog cannot be closed.
- Forms: one label column of 230 points in all dialogs. Inputs are 26 points high. Number fields are 114 points wide, with the unit after the field. A field with an error has a frame in the error color. Theme, density, and lookup mode use segmented buttons.
- Dialogs stay in the center of the window. They keep no position.

- Add hosts: a multi-line text field, one target per line, and the fields of `HostConfig` with the defaults.
  It shows the count of targets after expansion before the user clicks **Add**.
- Edit hosts: the fields of `HostPatch`. A field that differs between the selected hosts shows "(mixed)" and stays unchanged unless the user edits it.
- Settings: the keys of section 3.4, in five sections: Probe defaults, State detection, DNS resolution, Appearance, and Advanced (update rate and the events file).
  Each label has a description as hover text. With View > Debug, the hover text also names the key.
  **Restore defaults** sets the shown values to the defaults. The columns, their widths, and the pin stay.
  **Apply and save** is disabled until a value differs from the opened settings and all values are valid.
  An error of `Settings::validate` names the label, not the key.
- Privilege error: section 8.1.
- File picker (`filepicker.rs`, ADR-012) for import and export, in the style of the GUI:
  - A path field (Enter goes to the folder), Up, and Home.
  - Folders first, then files, each in natural order. Each row has a drawn folder or page, the name, the size, and the local time of the last change.
  - A filter "Host lists" (`*.csv`, `*.txt` for an import, `*.csv` for an export) or "All files", and the option "Hidden files".
  - Keys: Up and Down select, Enter opens a folder or picks a file, Backspace goes up, Esc closes.
  - An export has a file name field. A name without an extension gets `.csv`. A file that exists needs a second click on **Replace**.
  - **System dialog...** opens the file dialog of the desktop (rfd with the xdg portal).
  - It starts in the folder of the last import or export of the session, else in the home folder. It reads a folder only on a change.

### 7.6 Performance rules for the GUI

- Do not allocate per row per frame. Format numbers into a reused `String`.
- Do not request a repaint in a loop. Repaint comes from the engine callback and from user input.
  The one exception: while a state change highlight shows, the table asks for a repaint after 250 ms. This ends 2 s after the last change.
- Show the frame time in a debug overlay (View, Debug) in debug and release builds.
- Measure the time in `App::draw`, including the first table layout. Tessellation and GPU rendering are outside this measurement. See section 10.3 for the frame budget.

## 8. Platform integration

### 8.1 Privileges on Linux

At start, the engine tries the socket types of section 4.5.
If no ICMP socket opens, the GUI shows a dialog with this text and these commands:

    pingtool cannot open an ICMP socket.
    Do one of these steps, then start pingtool again.

    Permit ping sockets for all groups (also used by the ping command):
      echo 'net.ipv4.ping_group_range = 0 2147483647' | sudo tee /etc/sysctl.d/60-ping-group.conf
      sudo sysctl --system

    Or give the binary the raw socket capability:
      sudo setcap cap_net_raw+ep /path/to/pingtool

The dialog shows the real path of the binary from `std::env::current_exe()`.
Most current distributions with systemd set `ping_group_range` to `0 2147483647` by default.
A capability on the file is lost when you copy or update the file.

### 8.2 Paths

Use `directories::ProjectDirs::from("", "", "pingtool")`. On macOS all three files are in `~/Library/Application Support/pingtool/`.

| File | Linux | Windows |
|---|---|---|
| `settings.toml` | `$XDG_CONFIG_HOME/pingtool/` | `%APPDATA%\pingtool\config\` |
| `hosts.csv` | `$XDG_DATA_HOME/pingtool/` | `%APPDATA%\pingtool\data\` |
| `events-*.csv` | `$XDG_DATA_HOME/pingtool/` | `%APPDATA%\pingtool\data\` |

- Write `hosts.csv` 2 s after the last change, and at exit.
- Write to a temporary file in the same directory, then rename it over the old file.

### 8.3 Host list format

Import and export use one format.

```
# Lines that start with # are comments. Empty lines are ignored.
# target[,label[,interval_ms[,timeout_ms[,payload_len[,ttl[,df]]]]]]
fw01.cyberdyne.example,core firewall
192.0.2.0/28
192.0.2.100-192.0.2.120,,500,800
198.51.100.7-12
2001:db8::1,,,,64,,0
```

- An empty field uses the default.
- A CSV header line `target,label,...` is optional.
- Target forms:
  - An IPv4 or IPv6 address.
  - A hostname.
  - A range `a.b.c.d-a.b.c.e` or `a.b.c.d-e`.
  - A CIDR prefix. For IPv4 prefixes `/30` and shorter, the parser excludes the network and broadcast addresses.
- An expansion of more than 65 536 targets is an error. IPv6 prefixes shorter than `/112` are an error.
- The importer skips a duplicate target with the same settings. The add dialog shows the count of skipped lines.
- The importer reports a line with an error and its line number. It imports the other lines.

Import only: the target list of the old Windows tool "Ping Tool".

- The import detects it by its title: one of the first 5 lines that are not empty starts with "* Ping Tool Targetlist" (any case).
- Each line gives its first IPv4 address, as the regular expression `\b\d{1,3}(\.\d{1,3}){3}\b` with each number from 0 to 255 finds it. The list number, the name in parentheses, and all other text are ignored. The hosts get the defaults.
- Lines that start with "*" are the title. A line with text but without an IPv4 address is an error with its line number.
- The import report says that the file was such a list.

The import reads UTF-8 (with or without a byte order mark), UTF-16 with a byte order mark, and other bytes as Latin-1 (Windows-1252 for the addresses).

### 8.4 CLI

```
pingtool-cli run   --hosts FILE [--interval MS] [--timeout MS] [--format table|jsonl]
pingtool-cli bench --count N [--interval MS] [--duration S]
```

- `run` prints a table every second, or one JSON object per state change with `--format jsonl`.
- `bench` pings `N` addresses in `127.0.0.0/8` (start at `127.0.0.1`) and prints send jitter percentiles, replies per second, process CPU time, and peak RSS. On macOS use `N` entries sharing `127.0.0.1`.
- Exit status: 0 for a normal stop, 1 for a usage error, 2 if no ICMP socket opens.

## 9. Build and packaging

### 9.1 Targets and linkage

| Artifact | Rust target | Linkage |
|---|---|---|
| Linux GUI | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | Rust code static. Dynamic link to glibc only. OpenGL, EGL, X11, Wayland, and xkbcommon load at run time. |
| Linux CLI | `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl` | Fully static |
| Windows GUI | `x86_64-pc-windows-msvc` | One `.exe`, static CRT, system DLLs only |
| Windows CLI | `x86_64-pc-windows-msvc` | Same |
| macOS GUI and CLI | `aarch64-apple-darwin` and `x86_64-apple-darwin` | Universal binaries with system frameworks |

A fully static Linux GUI is not possible.
A GUI must load the OpenGL driver and the display libraries of the system at run time.
A static musl binary cannot load glibc libraries.
The winit and glutin crates, which eframe uses, load these libraries with `dlopen`.
So the GUI binary has no link-time dependency on them, and it runs on any desktop that has a working OpenGL driver.

To run on older distributions, build against glibc 2.28:

    cargo install cargo-zigbuild
    cargo zigbuild --release -p pingtool-gui --target x86_64-unknown-linux-gnu.2.28

CI and release builds use the same x86_64 Linux host compiler for both target architectures.
The reusable `zig.yml` workflow checks the archive cache and fetches Zig once per run on a miss.
It tries three mirrors with time limits, then ziglang.org. It verifies the signature, signed file
name and SHA-256 digest before sharing the archive. Each build checks the digest again before
extraction. To upgrade Zig, update the version and checksum in `scripts/zig.sh` together using
the [Zig download index](https://ziglang.org/download/index.json).

CI check for the Linux GUI. The build fails if the output shows a library that is not on this list:

    ldd target/.../pingtool-gui | awk '{print $1}'
    # allowed: linux-vdso.so.1, libc.so.6, libm.so.6, libgcc_s.so.1, ld-linux-*.so.*, libdl.so.2, libpthread.so.0

`.cargo/config.toml`:

```toml
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]

[target.x86_64-unknown-linux-musl]
rustflags = ["-C", "target-feature=+crt-static"]
```

Release profile:

```toml
[profile.release]
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true
```

### 9.2 Renderer

- Linux: the `glow` renderer of eframe (OpenGL 3 or OpenGL ES 2 through EGL or GLX).
- Windows: the `wgpu` renderer with DirectX 12. It falls back to WARP (software) on machines without a GPU driver, for example in virtual machines.
- macOS: `wgpu` with Metal.
- Select the renderer with cargo features of `pingtool-gui`. The default feature depends on the target OS.
- Check the current default renderer of eframe when you create the repository, and set the features explicitly.

### 9.3 Packages

- Linux: a `.tar.gz` with the binary, a `.desktop` file, the icon as SVG (`packaging/pingtool.svg`) and as 256 px PNG, and the README.
  `scripts/render-icon.py` makes the PNG from the shapes of the SVG. The window icon (`app::icon`) draws the same shapes.
  An AppImage is optional. An AppImage cannot hold `cap_net_raw`, so it needs `ping_group_range`.
- macOS: [universal ZIP](macos.md) with `pingtool.app` and `pingtool-cli`, both signed ad hoc, plus a separate SHA-256 file.
- Windows: a `.zip` with the `.exe`. Use `#![windows_subsystem = "windows"]` in release builds of the GUI.

## 10. Tests

### 10.1 Unit tests

- `packet.rs`: checksum against known vectors, and build and parse for IPv4 and IPv6.
  Also raw IPv4 with header, truncated buffers, and error messages with an embedded original packet.
- `target.rs`: all forms of 8.3, limits, errors with line numbers.
- `stats.rs`: average 10, loss window, jitter, late replies, reset.
- `state.rs`: every transition of 5.1, hysteresis, priority of `PAUSED`.
- `scheduler.rs`: start spread, epoch invalidation, skip after a late loop, use a fake clock.
- `hostfile.rs`: round trip import and export.

The engine takes a `Clock` trait and a `Backend` trait, so these tests use fakes and run without sockets.

### 10.2 Integration tests

- Loopback: 2000 hosts `127.0.0.1` to `127.0.7.208`. Linux answers ICMP for all of `127.0.0.0/8`. On macOS use 2000 entries on `127.0.0.1`. All hosts must be `UP` within 3 s.
- On macOS, test 500 entries on `::1` over a 2.3 s interval to stay below the ICMPv6 rate limit. Require all 500 UP within 3 s without loss.
- Test the same [universal ZIP](macos.md) on both architectures. Verify the checksum, architectures, signatures, GUI rendering, initial CSV events and CLI loopback results. All 2000 entries on the silent loopback target must reach `DOWN` with reason `no reply` and no send errors.
- Loss and delay: `tests/netns/` scripts create a user and network namespace with `unshare -rn`, add a veth pair, and set `tc qdisc ... netem loss 10% delay 20ms`.
  Inside the namespace, write `0 2147483647` to `/proc/sys/net/ipv4/ping_group_range`.
  The kernel module `sch_netem` must be loaded.
  Expect a loss window of 10 % plus or minus 3 %, and RTT 20 ms plus or minus 1 ms.
- Unreachable: an address in an unused subnet behind the veth pair, with a route that the peer rejects with `ip route add prohibit`. Expect `DOWN` with an ICMP reason.
- Permission: with `ping_group_range` set to `1 0` in the namespace and no capability, `pingtool-cli run` must exit with status 2.
- Run `tests/netns/run-all.sh` with `PINGTOOL_NETNS_STRICT=1` in CI. The suite checks unreachable destinations with both datagram and raw sockets, missing permissions, and packet loss and delay. A skipped case fails the run.
- `tests/gui/monitor.py` runs the x86_64 Linux release GUI under Xvfb with software OpenGL.
  For each theme, it monitors 2000 loopback targets sorted by RTT for 20 s and checks that the event log shows all targets as `UP`.
  It checks all seven summary symbols in grayscale at 1280 × 800 and 1× scale. The maximum UI frame time must meet section 10.3.

### 10.3 Performance targets

Measure with `pingtool-cli bench` and with the GUI debug overlay, on loopback, in release builds.

| Measurement | Target |
|---|---|
| Hosts at 1 s interval | 2000. Stretch target 10 000 at 1 s. |
| Send time against the plan | 99th percentile under 2 ms |
| RTT against `ping -c 100 127.0.0.1` | Mean difference under 0.05 ms |
| Engine CPU at 2000 hosts | Under 5 % of one core |
| GUI frame time with 2000 rows, sorted by RTT | Under 8 ms on a laptop CPU from 2020 or later |
| Memory at 2000 hosts | Under 100 MB RSS |
| Data age in the GUI | Under 2 snapshot intervals |

The Windows x64 release build reached 2,000 loopback hosts in 1.01 s with a 1 s interval,
p99 send deviation at most 1.7 ms, and a median of 15.3% of one CPU core across three
12-second runs as a standard user.

The [macOS measurements](macos.md#native-results) cover Apple silicon and Intel.
The functional checks passed on both. CPU exceeded the 5% goal and some runs
exceeded the p99 send deviation target.

## 11. Milestones

Each milestone ends with its acceptance checks green in CI.

| Milestone | Content | Acceptance |
|---|---|---|
| M0 | Workspace, CI (fmt, clippy with `-D warnings`, tests), cross builds of section 9.1, `ldd` check | CI builds all four artifacts |
| M1 | `packet`, `target`, `stats`, `state`, `scheduler`, Linux backend (echo only), resolver, CLI `run` and `bench` | Unit tests, loopback test, performance targets for the engine |
| M2 | GUI: table, summary bar, add field, add dialog, sort, filter, selection, pause, resume, reset, remove with undo, status bar, privilege dialog, persistence | 2000 loopback hosts in the GUI, frame time target, restart keeps the host list |
| M3 | Detail panel with plot, event log and CSV file, edit dialog, settings dialog, column choice, import and export, zoom | Round trip of a host file, events file content matches the GUI |
| M4 | ICMP errors (error queue and raw), socket groups for TTL and DF, IPv6 complete, `continuous` resolve | netns tests for loss, delay, unreachable, and permission |
| M5 | Windows backend, Windows build, renderer features | 2000 hosts on Windows 10 or later without administrator rights |
| M6 | Packages, README, CHANGELOG | Clean install on Debian 12, Ubuntu 22.04, Fedora current, and Windows 11 |
| M8 | Native macOS GUI, CLI and universal ZIP | [Native tests on Intel and Apple silicon](macos.md), including 2000 replies and 2000 timeouts without elevated rights |

## 12. Decisions and reasons

| Decision | Reason |
|---|---|
| One engine thread, no locks on host state | One thread owns the host state and schedules probes without locking each host. CPU use varies by backend. |
| Snapshot pull at 4 Hz, no event per ping | A human cannot read faster updates. The GUI cost stays constant with the host count. |
| Kernel receive timestamps on Linux and macOS | A slow loop or a slow GUI frame does not change the RTT. |
| One socket per `(family, ttl, df)` on Linux | TTL and DF are socket options. Per-host sockets do not scale to 2000 hosts. |
| One datagram socket per family on macOS | Darwin can deliver the same reply to multiple sockets. The engine serializes changes to TTL and DF before sending. |
| Unprivileged datagram ICMP socket first on Linux | No root and no capability on most current distributions. |
| ICMP helper API on Windows | Raw sockets on Windows need administrator rights. |
| `dns-lookup` with a thread pool, not a pure Rust resolver | The system resolver honors `/etc/hosts`, NSS, and the Windows name resolution. No async runtime is necessary. |
| glibc GUI binary, musl CLI binary | A static musl binary cannot load the OpenGL driver of the system. |
