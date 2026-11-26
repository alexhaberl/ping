---
id: F020
title: Column choice and zoom
status: planned
phase: P04
tags: [gui]
decisions: []
files: [crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/app.rs]
---

## Goal
The user selects the visible columns and the GUI scale.

## Requirements
- Spec: docs/spec.md sections 3.4 (ui.columns, ui.zoom), 7.3.
- View menu or header context menu: show, hide, and reorder columns. Stored in ui.columns.
- Ctrl+plus and Ctrl+minus change ui.zoom. Stored in settings.toml.

## Acceptance
- Column choice and zoom survive a restart.
