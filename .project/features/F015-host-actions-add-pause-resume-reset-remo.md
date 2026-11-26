---
id: F015
title: Host actions: add, pause, resume, reset, remove with undo, keys
status: planned
phase: P03
tags: [gui]
decisions: [ADR-002]
files: [crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/table.rs]
---

## Goal
The user adds hosts and acts on the selection.

## Requirements
- Spec: docs/spec.md sections 6.3, 7.1 (top panel), 7.3 (context menu, keys), 7.5 (add dialog).
- Add field with name, IP, range, or CIDR. Pause all, Resume all.
- Add dialog: multi-line targets, HostConfig fields with defaults, count after expansion, count of skipped lines.
- Context menu on the selection: Pause, Resume, Reset counters, Copy target, Copy IP, Remove. ('Edit settings...' comes in M3.)
- Remove without a dialog; bar 'Removed n hosts - Undo' for 10 s. Undo adds the hosts again with the same configuration.
- 'Remove all hosts' shows the count in the menu item.
- Pause shows PAUSED at once; the next snapshot shows the applied state.
- Keys: Space, Delete, Ctrl+F. (Enter and zoom keys come in M3.)

## Acceptance
- Add 192.0.2.0/28 gives 14 hosts. Pause, resume, reset, remove, and undo work on a multi-selection.
- A parse error in the add field shows next to the field and adds nothing.
