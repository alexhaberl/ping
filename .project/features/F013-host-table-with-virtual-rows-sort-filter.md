---
id: F013
title: Host table with virtual rows, sort, filter, selection and sparkline
status: done
phase: P03
tags: [gui]
decisions: [ADR-002, ADR-009]
files: [crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/main.rs, crates/pingtool-core/src/format.rs]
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
- 18 unit tests pass for table.rs. 35 tests pass for pingtool-gui.
- Sort keys: natural order of text (sw2 before sw10, no case), numeric IP with IPv4 first, missing values last in both directions, state by severity, stable with the HostId as the last key.
- Filter: target, label, IP, and reverse name, ASCII case-insensitive, combined with a state filter. 'Freeze order' keeps the order, the values update, new rows come at the end.
- Selection by HostId: click, Ctrl-click, Shift-click in the view order, Ctrl+Shift-click, Ctrl+A. It survives sorts and snapshots. Removed hosts leave the selection. A change sends Command::Select with the first selected host.
- The view is built again only when the snapshot, the sort, the filter, or the freeze changes.
- Release build, 2000 loopback hosts, 20 s, window on this machine (aarch64):
  - Sorted by RTT: 237 frames, mean 0.98 ms, max 4.2 ms, 0 frames above 8 ms.
  - Sorted by state: 201 frames, mean 0.85 ms, max 8.8 ms, 1 frame above 8 ms (very probably the first frame).
  - The time is that of the ui code, measured in App::draw. It does not include tessellation and the GPU.
- Sparkline with the painter, a lost probe is a full bar in the DOWN color. Sort direction is a triangle from the painter.
- Tooltips: the state cell gives the meaning, the thresholds, and the reason. 'State since' gives the local time with the UTC offset (new: format::rfc3339_local).
- Columns come from ui.columns. The defaults are those of spec 7.3.
- Also in this feature: Ctrl+F puts the focus on the filter (planned for F015). Hidden option --sort KEY for tests.
- NOTE: No person looked at the table yet.
