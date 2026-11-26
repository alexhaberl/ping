---
id: F021
title: Import and export of host lists
status: done
phase: P04
tags: [gui]
decisions: []
files: [crates/pingtool-gui/src/app.rs, crates/pingtool-core/src/hostfile.rs, crates/pingtool-gui/Cargo.toml]
---

## Goal
The user loads and saves host lists as files.

## Requirements
- Spec: docs/spec.md section 8.3.
- File menu: Import..., Export... (all hosts or the selection). File dialogs with rfd and the xdg-portal feature.
- Import shows the count of added hosts, skipped duplicates, and lines with errors and their line numbers. It imports the other lines.

## Acceptance
- 1 new hostfile test and 2 app tests pass. 62 tests pass for pingtool-gui.
- App test with the engine on the fake backend: 4 hosts with label (with a comma), interval, timeout, payload, TTL, DF, family, and pause. Export, remove all, import gives the same 4 host configurations in the same order. A second import skips all 4 as duplicates.
- Import skips a host that exists with the same settings (hostfile::parse_for_import). The import dialog shows the added hosts, the skipped duplicates, and each line with an error and its line number. The other lines are imported (app test: lines 2 and 3 have errors, line 1 is added).
- File menu: 'Import hosts...', 'Export all n hosts...', 'Export n selected hosts...'. The export writes all 9 fields (ADR-010) with a temporary file and a rename.
- File dialogs with rfd and xdg-portal on their own thread. The window keeps its updates while a dialog is open.
- check-ldd.sh passes for the GUI with rfd: libc, libm, libgcc_s only. readelf shows no GTK library.
- Not tested: the portal dialog itself. It needs a person to pick a file.
- NOTE: No person used import and export in the window yet.
