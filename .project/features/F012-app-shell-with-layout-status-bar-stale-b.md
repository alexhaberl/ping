---
id: F012
title: App shell with layout, status bar, stale banner and privilege dialog
status: done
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
- 17 unit tests pass for pingtool-gui. clippy is clean.
- The GUI starts with 'pingtool --hosts FILE', starts the engine, and shows menu, alert area, temporary host list, detail panel (can hide), event panel (can hide, collapsible), and status bar.
- Status bar: backend mode, host count, sends for each second, data age, foreign, skipped, clock steps, send again.
- Real window on this machine, 19 hosts, 10 s: 40 snapshots (4 Hz) and 93 frames. egui draws two frames for each repaint request from another thread. No frames between snapshots.
- Idle engine (one host at a 1 h interval), 10 s: 2 snapshots and 16 frames. This is the watchdog of 1 s, which shows the data age and the banner when no snapshot comes.
- Data age is the newer of the snapshot time and Engine::loop_age(), because an idle engine publishes nothing. The banner 'Engine not updating - data age n s' shows above 4 * publish_ms, and the list then draws all rows as STALE with the hatch.
- The privilege dialog: a headless egui test shows the heading, the commands of spec 8.1, and the real binary path. With other start errors the dialog shows the error text.
- Debug overlay (View, Debug): frame time of the ui code, frames in the last second, the state gallery.
- Window icon: a ring in a color that no state uses (test).
- Not tested: the banner with a real hung engine, and the dialog with a real missing permission (F026, netns).
- NOTE: No person looked at the window yet. The host list is temporary until F013.
