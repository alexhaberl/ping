---
id: F018
title: Events: engine events, CSV writer, event panel
status: done
phase: P04
tags: [core, gui]
decisions: [ADR-001, ADR-002]
files: [crates/pingtool-core/src/events.rs, crates/pingtool-core/src/engine.rs, crates/pingtool-core/src/format.rs, crates/pingtool-gui/src/eventlog.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-cli/src/main.rs]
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
- 5 unit tests for events.rs, 1 for the formats, 2 engine tests, 1 panel test pass. 187 tests pass for pingtool-core, 50 for pingtool-gui.
- Engine test: for a pause, a resume, a DOWN, and a recovery, the lines of the events file equal the events of the snapshot, field for field.
- Rollover test with a fixed offset of +01:00: an event at 23:59:59 goes to events-2026-11-26.csv, the event 1 s later to events-2026-11-27.csv. Each new file has the header line time,id,target,from,to,reason. An existing file gets no second header.
- Times are RFC 3339 in local time with the UTC offset, for example 2026-11-26T19:05:08.600+01:00. A reason with a comma is quoted.
- The writer thread gets the events through a channel. The engine never waits for the disk. The end of the engine writes the queued events.
- New command SetEventDir. log.csv false stops the writing, SetSettings can start it again.
- Real run, 40 demo hosts, 6 s: the GUI wrote 47 events to the data directory: 32 UP, 7 DEGRADED, 7 DOWN with 'no reply', 1 UNRESOLVED with the resolver error.
- Event panel (eventlog.rs): collapsible, newest first, virtual rows, local time with the full timestamp in the tooltip, state cells from the registry.
- CLI --format jsonl and the table now print the local time with the UTC offset.
- The snapshot keeps the newest 1000 events (F009). The GUI shows them.
