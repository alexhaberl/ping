---
id: F020
title: Column choice and zoom
status: done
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
- 2 table tests and 2 app tests pass. 60 tests pass for pingtool-gui.
- View, Columns and the context menu of a column header: show, hide, and move each column. The State column cannot be hidden, because the table must show the state of each host (decision of this feature, from the HMI rules).
- A change of the columns writes ui.columns to settings.toml. A change from the header menu applies in the next frame, so the header and the rows of one frame have the same columns.
- The column widths belong to one set of columns (id_salt with the columns).
- Zoom: Ctrl+plus, Ctrl+minus, and Ctrl+0 of egui, or View, Zoom with Smaller, Larger, and 100 %, or the settings dialog. The app keeps the factor from 0.5 to 3.0 and writes it to ui.zoom.
- App test: columns and zoom go into settings.toml. A new app with the loaded settings has the same columns and the same zoom.
- Real start with zoom 1.5 and four columns in settings.toml: the app started, and the file stayed unchanged. A different zoom in egui would have caused a write, so egui used 1.5.
- NOTE: No person looked at the column menu and the zoom yet.
