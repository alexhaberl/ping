---
id: F009
title: Engine loop, commands and snapshot publish
status: done
phase: P02
tags: [engine]
decisions: [ADR-001, ADR-002]
files: [crates/pingtool-core/src/lib.rs, crates/pingtool-core/src/engine.rs, crates/pingtool-core/src/engine/tests.rs, crates/pingtool-core/src/snapshot.rs, crates/pingtool-core/src/events.rs]
---

## Goal
The engine thread that joins scheduler, backend, resolver, stats, and state, and publishes snapshots.

## Requirements
- Spec: docs/spec.md sections 4.1, 4.2, 4.4, 4.8, 5.1 (STALE).
- Public API exactly as in 4.1: Engine::start, send, snapshot, backend_info, shutdown; enum Command.
- Main loop of 4.2 with the 10 ms cap.
- Probe matching of 4.4: key (IpAddr, seq), one sequence counter per address, token check, diag.foreign, old epochs dropped without a count.
- A failed resolve gives UNRESOLVED and no probes; unresolved_counts_as_lost of 4.7.
- Snapshot of 4.8: Arc<str> strings, dirty flag per row, counts per state, diag, publish only when changed, then the repaint callback.
- Command::Select gives a DetailSnapshot. The events field stays empty until M3.
- The engine is generic over Clock and Backend, so tests run with fakes and without sockets.

## Acceptance
- 43 engine tests pass, 3 runs in sequence. 42 use the fake backend and the fake clock and open no socket.
- Covered: add, reply, timeouts to DEGRADED and DOWN, recovery, late reply, pause and resume, reset, remove, update with a new epoch, update of the target, foreign replies (6 causes), short payload, two hosts with one address, clock step, full send buffer, send error, ICMP error, hostname, reverse name, failed lookup, unresolved_counts_as_lost, family without a socket, STALE, Select, SetSettings, event log.
- No snapshot and no repaint when nothing changed (all hosts paused, 5 s).
- One test uses the real backend: 127.0.0.1, localhost, and 127.0.0.9 are UP in less than 3 s.
- Differences from spec 4.1 and 4.8:
  - Engine::start takes Vec<HostConfigWithoutId>. The engine gives all identifiers.
  - Snapshot.events holds the newest 1000 events with a sequence number, not only the events since the last snapshot. A front end that does not read a snapshot loses no event.
  - RowSnapshot has spark_len, because an empty cell and a lost probe are both None.
  - Engine::loop_age() shows a fault of the engine. The age of the snapshot does not, because an idle engine publishes nothing. F012 must use loop_age() for the banner.
  - A probe stays 10 s after its timeout, so the engine can count a late reply.
- The engine records state-change events now. The CSV writer and the panel are F018.
- A retry of a failed lookup after retry_s is F025.
