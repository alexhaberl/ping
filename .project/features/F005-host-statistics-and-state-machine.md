---
id: F005
title: Host statistics and state machine
status: planned
phase: P02
tags: [engine]
decisions: [ADR-001]
files: [crates/pingtool-core/src/stats.rs, crates/pingtool-core/src/state.rs]
---

## Goal
Per-host counters and the state that follows from them.

## Requirements
- Spec: docs/spec.md sections 3.3, 5.1, 5.2, 10.1.
- HostStats with counters, min, max, sum, RFC 3550 jitter, a ring buffer of 600 results.
- Derived values: average 10, loss window, late replies do not change lost.
- State enum with COUNT, and the conditions of 5.1 with the priority PAUSED, UNRESOLVED, PENDING, DOWN, DEGRADED, UP, and STALE.
- Hysteresis with up_after. Reason text of 5.2.
- Pure functions on plain data. No clock call inside; the caller passes the time.

## Acceptance
- Unit tests: average 10, loss window, jitter, late replies, reset, every transition of 5.1, hysteresis, priority of PAUSED.
