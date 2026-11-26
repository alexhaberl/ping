---
id: F005
title: Host statistics and state machine
status: done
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
- 32 unit tests pass: 13 for stats.rs and 19 for state.rs.
- stats.rs: counters, minimum, maximum, average, average 10, loss window, RFC 3550 jitter, late replies, history of 600 results, reset.
- state.rs: each transition of spec 5.1, the two thresholds for DEGRADED, hysteresis with up_after, and the priority PAUSED, UNRESOLVED, STALE, PENDING, DOWN, DEGRADED, UP.
- The functions read no clock. The caller gives the time and the stale flag.
- Design: is_down() gives the DOWN latch after each completed probe. The engine keeps the result for the next call.
- A loss window of 0 % never gives DEGRADED, also with loss_warn_pct = 0.
