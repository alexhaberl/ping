---
id: F014
title: Summary bar with state counts and state filter
status: done
phase: P03
tags: [gui, hmi]
decisions: [ADR-009]
files: [crates/pingtool-gui/src/summary.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/semantics.rs]
---

## Goal
One line that shows the count of each state and filters the table.

## Requirements
- Spec: docs/spec.md section 7.2.
- One item per state with shape, label, count from snapshot.counts. DOWN is first.
- An item with count 0 is dim but keeps its position.
- A click filters the table to that state; a second click clears it.
- The DOWN item has a frame when its count is not 0.

## Acceptance
- 3 unit tests pass for summary.rs. 1 new engine test.
- The bar has one item for each state at a fixed position: DOWN, UP, DEGRADED, UNRESOLVED, PENDING, PAUSED, STALE. Each item has the shape, the label, and the count.
- An item with count 0 is dim and keeps its position. The DOWN item has a frame in the DOWN color when its count is not 0.
- A click sets the state filter of the table. A second click clears it. The filter row shows the active state filter and a button 'Show all states'. The state filter combines with the text filter (table test from F013).
- Engine test: with hosts in UP, DOWN, PAUSED, and UNRESOLVED, the count of each state equals the number of rows in that state.
- Decision of this feature: when the data is old (engine not updating), the bar counts all hosts as STALE, the same as the table. The bar never shows an old UP count as current.
- The GUI started with the 40 demo hosts and stopped without an error.
- NOTE: No person looked at the bar yet.
