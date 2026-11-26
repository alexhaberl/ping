---
id: F013
title: Host table with virtual rows, sort, filter, selection and sparkline
status: planned
phase: P03
tags: [gui]
decisions: [ADR-002, ADR-009]
files: [crates/pingtool-gui/src/table.rs]
---

## Goal
The center table that stays fast with 2000 rows.

## Requirements
- Spec: docs/spec.md sections 6.2, 7.3, 7.6.
- egui_extras::TableBuilder with body.rows. Columns and defaults of the table in 7.3. Headers give the unit.
- View is a Vec<usize> into snapshot.rows; rebuild only when seq, sort column, or filter changes. Stable sort, HostId as last key. Sort keys of 7.3.
- Text filter on target, label, IP, name, case-insensitive; combines with a state filter. 'Freeze order' option.
- Selection: HashSet<HostId> and anchor; click, Ctrl-click, Shift-click, Ctrl+A. It survives sorts, filters, snapshots.
- Sparkline with the painter; a lost probe is a full bar in the DOWN color from the registry.
- Tooltips: thresholds on the state cell, absolute time with UTC offset on 'State since'.
- No allocation per row per frame.

## Acceptance
- Unit tests for sort keys (natural order, numeric IP, missing last), filter, and range selection.
- 2000 loopback hosts sorted by RTT: frame time under 8 ms in the debug overlay, release build.
