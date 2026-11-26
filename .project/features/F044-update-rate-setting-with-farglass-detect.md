---
id: F044
title: Update rate setting with farglass detection
status: done
phase: P08
tags: [gui, engine]
decisions: []
files: [crates/pingtool-core/src/model.rs, crates/pingtool-core/src/engine.rs, crates/pingtool-core/src/snapshot.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/table.rs, docs/spec.md, README.md, CHANGELOG.md]
---

## Goal
A lower redraw rate in a farglass session, where each frame makes the host hash and send the whole window. ui.update_rate = auto, 1, 2, or 4 Hz replaces ui.publish_ms. Auto is 1 Hz when XDG_SESSION_DESKTOP is farglass or XDG_SESSION_TYPE is web, else 4 Hz. A dropdown in Settings > Advanced.

## Requirements

## Acceptance
ui.update_rate (auto, 1, 2, 4) replaces ui.publish_ms; the engine uses UiSettings::publish_ms(). Auto is 1 Hz when XDG_SESSION_DESKTOP=farglass or XDG_SESSION_TYPE=web (read once), else 4 Hz. Settings > Advanced has an Update rate dropdown; Auto shows the resolved rate and why. The state-change highlight repaints at the update rate. A 0.2.0 settings.toml with publish_ms loads; the key is ignored. Tests: detection, interval per rate, toml round trip, old key loads; GUI tests use a skipped publish_ms_override of 50 ms. Live: 7 s run (debug) used 40 CPU ticks with XDG_SESSION_DESKTOP=farglass against 69 without. spec 3.4/8/10, README, CHANGELOG updated.
