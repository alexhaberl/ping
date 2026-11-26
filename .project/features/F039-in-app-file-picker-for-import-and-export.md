---
id: F039
title: In-app file picker for import and export
status: done
phase: P08
tags: [gui]
decisions: [ADR-012, ADR-011]
files: [crates/pingtool-gui/src/filepicker.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/theme.rs, crates/pingtool-gui/src/main.rs, docs/spec.md, README.md]
---

## Goal
Import and export use a file picker in the GUI style, with the desktop dialog as a fallback.

## Requirements

## Acceptance
- filepicker.rs is a modal picker in the GUI style (theme tokens): path field, Up, Home, folders first in natural order, drawn folder and page icons, size and local time, filter Host lists or All files, Hidden files, keys Up, Down, Enter, Backspace, Esc.
- Import opens it in Open mode (*.csv, *.txt). Export opens it in Save mode with the name hosts.csv: a name without extension gets .csv, an existing file needs a second click on Replace (test save_path_adds_the_extension_and_existing_files_need_a_second_click).
- System dialog... hands over to the rfd portal dialog for the same import or export. The picker starts in the folder of the last use in the session.
- It reads a folder only on a change. The table keys are off while any dialog is open (Table::keys_enabled).
- Tests: list_shows_folders_first_and_only_host_lists, open_enters_folders_and_picks_files, size_text_uses_binary_units, picker_draws_without_a_window. 89 GUI tests pass.
- Not seen in a real window on this machine: no input tool to open the menu. ADR-012 records the decision. Spec 7.5 and the README describe it.
