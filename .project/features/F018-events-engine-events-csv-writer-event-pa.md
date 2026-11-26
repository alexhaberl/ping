---
id: F018
title: Events: engine events, CSV writer, event panel
status: planned
phase: P04
tags: [core, gui]
decisions: [ADR-001, ADR-002]
files: [crates/pingtool-core/src/events.rs, crates/pingtool-core/src/engine.rs, crates/pingtool-gui/src/eventlog.rs]
---

## Goal
State changes are visible in the GUI and stored in a file.

## Requirements
- Spec: docs/spec.md sections 4.9, 7.1 (bottom panel), 8.2.
- Event { time, id, target, from, to, reason } for each state change; address changes arrive with continuous resolve in M4.
- Snapshot.events carries the events since the last snapshot. The GUI keeps the newest 1000.
- A writer thread appends to events-YYYY-MM-DD.csv in the data directory if log.csv is true. RFC 3339 timestamps with UTC offset.
- Event panel: collapsible, state cells from the registry.
- CLI --format jsonl prints the same events.

## Acceptance
- The content of the events file matches the event panel for a pause, a DOWN, and a recovery.
- The file rolls over at local midnight (unit test with a fake date).
