---
id: F031
title: State emphasis and keyboard navigation
status: done
phase: P08
tags: [gui]
decisions: [ADR-009, ADR-002]
files: [crates/pingtool-gui/src/semantics.rs, crates/pingtool-gui/src/table.rs, docs/spec.md, README.md]
---

## Goal
A tint for DOWN rows, threshold emphasis for DEGRADED metrics, muted zero values, a 2 s transition highlight, and arrow-key navigation of the selection.

## Requirements

## Acceptance
- semantics.rs has row_tint (only DOWN, test only_down_has_a_row_tint), transition_tint, highlights, and TRANSITION (2 s).
- A DOWN row gets the tint and its Loss and Lost in the DOWN color. A DEGRADED row shows only the value over its threshold in the DEGRADED color (test only_the_values_that_caused_the_state_are_emphasized). Zero loss, lost and late are muted.
- State changes are found once per snapshot. The first snapshot, a change from PENDING, and pause or resume give no highlight. Old data gives none (test a_state_change_gets_a_highlight_but_the_first_snapshot_does_not). The highlight fades over 2 s with a repaint after 250 ms only while it shows.
- Up, Down, Page Up, Page Down, Home, End move the selection in view order and scroll to the row. Shift extends it from the anchor (test keys_move_and_extend_the_selection_in_view_order). Text fields keep their keys.
- The GUI ran on this machine: the DOWN rows had the tint and red loss values, and zero values were muted. Spec 6.1, 7.3, 7.6 and the README describe it.
