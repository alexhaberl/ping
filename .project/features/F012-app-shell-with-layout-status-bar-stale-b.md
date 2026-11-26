---
id: F012
title: App shell with layout, status bar, stale banner and privilege dialog
status: planned
phase: P03
tags: [gui]
decisions: [ADR-002, ADR-005, ADR-009]
files: [crates/pingtool-gui/src/main.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/dialogs.rs]
---

## Goal
The window with its panels, connected to the engine.

## Requirements
- Spec: docs/spec.md sections 5.1 (GUI stale check), 7.1, 7.6, 8.1.
- eframe start with the glow renderer, window icon. App owns the Engine handle and the view state.
- Panels of 7.1: menu, top panel, center, right panel (can hide), bottom panel (collapsible), status bar.
- Status bar: backend mode, host count, send rate, data age, diagnostic counters.
- Banner 'Engine not updating - data age n s' when the snapshot is older than 4 * publish_ms; then all rows use the STALE style.
- Privilege dialog with the text and commands of 8.1 and the real binary path.
- Repaint only from the engine callback and from user input. Debug overlay with the frame time (View, Debug).

## Acceptance
- The GUI starts, pings hosts given by a temporary test hook or hosts.csv, and the status bar updates.
- With no ICMP permission, the privilege dialog shows instead of a crash.
- The GUI is idle (no repaints) between snapshots.
