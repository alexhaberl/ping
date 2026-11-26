---
id: F009
title: Engine loop, commands and snapshot publish
status: planned
phase: P02
tags: [engine]
decisions: [ADR-001, ADR-002]
files: [crates/pingtool-core/src/lib.rs, crates/pingtool-core/src/engine.rs, crates/pingtool-core/src/snapshot.rs]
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
- Engine tests with FakeBackend and fake clock: add, reply, timeout to DOWN, late reply, pause and resume, reset, remove, update with epoch change, foreign reply.
- No snapshot is published when nothing changed.
