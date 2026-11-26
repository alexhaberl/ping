---
id: F021
title: Import and export of host lists
status: planned
phase: P04
tags: [gui]
decisions: []
files: [crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/dialogs.rs]
---

## Goal
The user loads and saves host lists as files.

## Requirements
- Spec: docs/spec.md section 8.3.
- File menu: Import..., Export... (all hosts or the selection). File dialogs with rfd and the xdg-portal feature.
- Import shows the count of added hosts, skipped duplicates, and lines with errors and their line numbers. It imports the other lines.

## Acceptance
- Export, remove all, import gives the same host list.
- The ldd check still passes (no GTK link).
