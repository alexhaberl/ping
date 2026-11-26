---
id: F016
title: Persistence of settings and host list
status: done
phase: P03
tags: [core, gui]
decisions: [ADR-001]
files: [crates/pingtool-core/src/config.rs, crates/pingtool-core/src/hostfile.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/main.rs, README.md]
---

## Goal
The host list and the settings survive a restart.

## Requirements
- Spec: docs/spec.md sections 8.2, 8.3, 10.1.
- Paths from directories::ProjectDirs::from("", "", "pingtool").
- hostfile.rs reads and writes the format of 8.3: comments, optional header, empty field is the default, errors with line numbers, duplicates skipped.
- hosts.csv is written 2 s after the last change and at exit. Write a temporary file, then rename.
- settings.toml is read at start; a missing file gives the defaults. A broken file gives a visible error and the defaults, and is not overwritten.
- The CLI uses hostfile.rs instead of its own reader.
- README: where the files are.

## Acceptance
- 8 unit tests pass for config.rs, 2 new tests for hostfile.rs, 1 new app test. 45 tests pass for pingtool-gui.
- Paths from ProjectDirs::from("", "", "pingtool"): settings.toml in the configuration directory, hosts.csv in the data directory.
- Round trip: hostfile::export then parse gives the same hosts, also with other defaults, also with a label that has a comma and quotes.
- write_atomic writes a temporary file in the same directory, syncs it, and renames it. No temporary file stays.
- The GUI writes hosts.csv 2 s after the last command that changes the host list, and at the exit (after one more snapshot, at most 1 s wait). App test: nothing is written before the delay. After the delay the file loads as the same hosts, with the pause.
- Real start with scratchpad XDG directories: a broken settings.toml gives a notice with the path and the cause, the defaults, and the file stays unchanged. A host list with one broken line gives a notice, the other hosts, and the copy hosts.csv.bak.
- With --hosts FILE the GUI does not write hosts.csv.
- The CLI used hostfile.rs since F010.
- Deviation from spec 8.3: the host list has two more optional fields, family and paused. Without them, a restart changes an IPv6-only host to Any and resumes a paused host. The parser takes up to 9 fields.
- README: the Files section gives the paths and the rules.
- Not tested: a restart of the real window after a change with the mouse. The app test covers the write and the load.
