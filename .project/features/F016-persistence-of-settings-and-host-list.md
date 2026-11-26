---
id: F016
title: Persistence of settings and host list
status: planned
phase: P03
tags: [core, gui]
decisions: [ADR-001]
files: [crates/pingtool-core/src/config.rs, crates/pingtool-core/src/hostfile.rs, crates/pingtool-gui/src/app.rs, README.md]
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
- Unit test: round trip of export and import.
- Restart of the GUI keeps the host list with labels and per-host settings.
