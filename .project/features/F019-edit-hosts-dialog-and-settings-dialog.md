---
id: F019
title: Edit hosts dialog and settings dialog
status: planned
phase: P04
tags: [gui]
decisions: [ADR-002]
files: [crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/app.rs]
---

## Goal
The user changes per-host settings of many hosts and the global settings.

## Requirements
- Spec: docs/spec.md sections 3.2, 3.4, 7.5.
- Edit hosts: HostPatch fields. A field that differs between the selected hosts shows '(mixed)' and stays unchanged unless edited.
- Settings dialog: all keys of 3.4. Apply sends Command::SetSettings and writes settings.toml.
- Input limits of 3.2 are checked in the dialog, with the limit in the error text.
- Context menu 'Edit settings...' and the Enter key open the edit dialog.

## Acceptance
- An edit of the interval of 100 mixed hosts changes only the interval.
- A changed down_after takes effect without a restart and survives a restart.
