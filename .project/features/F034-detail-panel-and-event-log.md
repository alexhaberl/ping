---
id: F034
title: Detail panel and event log
status: done
phase: P08
tags: [gui]
decisions: [ADR-009, ADR-002]
files: [crates/pingtool-gui/src/detail.rs, crates/pingtool-gui/src/eventlog.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/theme.rs, crates/pingtool-core/src/model.rs, docs/spec.md, README.md]
---

## Goal
The detail panel collapses without a selection unless pinned, and has actions and recent transitions. The event log has a header row, filters, copy, and a collapsed summary.

## Requirements

## Acceptance
- The detail panel shows only with a selection or with the pin (ui.detail_pinned, saved). Default width 320, min 240, resizable. Title bar with Pin and Close; Close clears the selection and the pin. Test the_detail_pin_is_saved_and_the_panel_needs_a_selection_or_the_pin.
- Buttons for the shown host only: Pause or Resume, Reset counters, Copy IP, Remove (undo bar), each tooltip names the host. Recent state changes: the last 10 events of the host with painted arrows (detail test).
- Event panel: column names, painted arrow, strong host for changes to DOWN, UNRESOLVED, STALE, weak reason for routine changes. Filters Selected hosts only and To state (test filter_by_selected_host_and_new_state). Copy gives TSV with a header line. The title shows the count and the last alarm, also collapsed (test title_and_copy_text). Newest first, so no auto-scroll is needed.
- The GUI ran on this machine with 46 hosts: without a selection the table used the full width and all 12 default columns showed, Reason included. Spec 7.1, 7.4, 3.4 and the README describe it.
