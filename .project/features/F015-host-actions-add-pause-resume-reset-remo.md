---
id: F015
title: Host actions: add, pause, resume, reset, remove with undo, keys
status: done
phase: P03
tags: [gui]
decisions: [ADR-002]
files: [crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/table.rs, crates/pingtool-core/src/backend/fake.rs, crates/pingtool-core/src/clock.rs, crates/pingtool-core/Cargo.toml]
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
- 4 new app tests pass with a real engine thread on the fake backend (feature test-util of pingtool-core). No packet leaves the host. 2 new dialog and table tests. 44 tests pass for pingtool-gui.
- Add field: '192.0.2.0/28' gives 14 hosts, 192.0.2.1 to 192.0.2.14. A text that is not valid shows the parse error next to the field, keeps the text, and adds nothing.
- On a selection of 7 hosts: Pause (PAUSED shows at once from the pending set, then from the snapshot), Resume, Reset counters, Remove, Undo. Undo adds the hosts with the same configuration (target, label, interval, and the other fields) and new identifiers.
- Copy target and Copy IP put one line for each selected host on the clipboard.
- Context menu items name the count: 'Pause 3 hosts', 'Remove 3 hosts'. A right click on a row that is not selected selects only that row.
- Remove has no dialog. The bar 'Removed n hosts' with Undo stays for 10 s. 'Remove all n hosts' in the Hosts menu shows the count.
- Add dialog: targets or host list lines, label, interval, timeout, payload size, TTL, DF, family. It shows the count after expansion, the skipped duplicates, and the lines with an error before Add.
- Keys when no text field has the focus: Space pauses the selection, or resumes it if all selected hosts are paused. Delete removes the selection. Ctrl+F came with F013.
- Not in this feature: 'Edit settings...' and the Enter key. They come with the edit dialog (F019).
- NOTE: The parse error uses the error color of egui, not the DOWN color of the registry.
- NOTE: No person used the actions in the window yet.
