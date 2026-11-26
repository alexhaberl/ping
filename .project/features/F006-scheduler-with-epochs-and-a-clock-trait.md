---
id: F006
title: Scheduler with epochs and a Clock trait
status: done
phase: P02
tags: [engine]
decisions: [ADR-001]
files: [crates/pingtool-core/src/scheduler.rs, crates/pingtool-core/src/clock.rs]
---

## Goal
Min-heaps for the next send and for probe timeouts that never need a search.

## Requirements
- Spec: docs/spec.md sections 4.3, 10.1.
- Two BinaryHeaps: next send per host, timeout per outstanding probe. Entries carry an epoch; old epochs are dropped on pop.
- Start spread: host i of N starts at now + i * interval / N. A new batch spreads over its own interval.
- Next send is the previous planned send plus the interval. A delay over one interval skips sends and counts diag.skipped.
- due_sends(now + 1 ms) returns all probes due in one pass.
- A Clock trait gives the time. Tests use a fake clock.

## Acceptance
- 12 unit tests pass with a fake clock: 11 for scheduler.rs and 1 for clock.rs.
- Start spread: host i of N starts at now + i * interval / N. 2000 hosts at 1 s give one send for each 500 us.
- Epoch: an entry with an old epoch, and an entry of a removed or paused host, is dropped without a search and plans no next send.
- Late loop: after a stop of 3.5 s the scheduler sends one probe, counts 2 skipped sends, and keeps the phase of the plan.
- The next send is the planned time plus the interval.
- Added clock.rs with the Clock trait, SystemClock, and FakeClock (tests only).
- NOTE: A send is due 1 ms before its planned time, because one pass sends all probes of the next 1 ms.
