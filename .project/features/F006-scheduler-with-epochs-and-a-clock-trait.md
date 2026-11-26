---
id: F006
title: Scheduler with epochs and a Clock trait
status: planned
phase: P02
tags: [engine]
decisions: [ADR-001]
files: [crates/pingtool-core/src/scheduler.rs]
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
- Unit tests with a fake clock: start spread, epoch invalidation, skip after a late loop.
