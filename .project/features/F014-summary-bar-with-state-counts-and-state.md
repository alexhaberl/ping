---
id: F014
title: Summary bar with state counts and state filter
status: planned
phase: P03
tags: [gui, hmi]
decisions: [ADR-009]
files: [crates/pingtool-gui/src/summary.rs]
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
- The counts equal the row counts per state. The click filter works together with the text filter.
