---
id: F019
title: Edit hosts dialog and settings dialog
status: done
phase: P04
tags: [gui]
decisions: [ADR-002]
files: [crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/main.rs]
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
- 3 dialog tests and 3 app tests pass. 56 tests pass for pingtool-gui.
- App test with the engine on the fake backend: 100 hosts with 4 different intervals, 3 timeouts, and 2 TTLs. The edit dialog shows the interval as mixed. A new interval of 2500 ms changes the interval of all 100 hosts. Timeout, TTL, and target of each host stay unchanged.
- The patch has only the fields that the user changed. A mixed field shows '(mixed)' with a button and stays unchanged until the user sets a value.
- The edit dialog checks the limits of spec 3.2 and names them: 'Interval must be from 100 to 3600000 ms.' An empty label removes the label.
- The settings dialog has all keys of spec 3.4 except ui.columns (F020). It uses Settings::validate, so the dialog and settings.toml have the same limits.
- App test: down_after = 1 in the dialog takes effect at once (the first lost probe gives DOWN) and is in settings.toml. load_settings gives the same settings, which a restart uses (F016).
- If settings.toml was broken at the start, Apply first copies it to settings.toml.bak (app test).
- 'Edit settings...' in the context menu and the Enter key open the edit dialog. File, Settings... opens the settings dialog.
- NOTE: No person used the dialogs in the window yet.
