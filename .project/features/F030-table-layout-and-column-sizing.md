---
id: F030
title: Table layout and column sizing
status: done
phase: P08
tags: [gui]
decisions: [ADR-009, ADR-002]
files: [crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-core/src/model.rs, docs/spec.md, README.md]
---

## Goal
Centered headers, monospace numbers and IPs, a fixed State column, Reason as remainder, measured and cached start widths, persisted widths, Fit column, an optional Target / IP column, and tooltips on clipped text.

## Requirements

## Acceptance
- Headers are centered and have the header token background and a border line. Numbers are right-aligned in monospace, IPs left-aligned in monospace, State since centered. Text cells truncate with a tooltip of the full text.
- The State column is exact (shape plus longest registry label) and not resizable. Reason is the remainder column. No horizontal scroll.
- Start widths are measured (header plus sort triangle, or widest value or template) only when the columns or the host count change. Test new_values_do_not_change_the_column_widths: 3+3 frames with new RTT, counter and reason values give the same widths and no width change.
- A longer new host widens a fitted column. A column with a user width keeps it (test a_longer_new_host_widens_a_fitted_column_only). In a narrow window the name columns shrink to at least 100 points (test text_columns_get_smaller_in_a_narrow_window_down_to_the_header).
- Dragged widths are saved in ui.column_widths and used after a restart (app test). Fit column and Fit all columns are in the header menu. The egui_extras double click on a border fits to the visible rows.
- Optional column target_ip: an IP target shows once (test target_ip_shows_an_ip_target_once).
- The GUI ran on this machine with 46 hosts, an IPv6 target among them, in dark and light: the widths stayed the same while pinging. Spec 7.3 and 3.4 and the README describe it.
