---
id: ADR-002
title: The GUI pulls a snapshot at 4 Hz, no message per ping
status: accepted
date: 2026-11-26
tags: [engine, gui]
superseded_by:
files: [crates/pingtool-core/src/snapshot.rs, crates/pingtool-gui/src/]
---

## Context
A human cannot read faster updates. A message per ping makes the GUI cost grow with the host count.

## Decision
The engine publishes an Arc<Snapshot> through ArcSwap every ui.publish_ms (250 ms), only when something changed, then calls the repaint callback. The GUI reads the newest snapshot at each frame.

## Consequences
The GUI never requests a repaint in a loop. New data for the GUI is a new snapshot field, not a new channel. pingtool-core has no GUI dependency, so the CLI uses the same engine.
