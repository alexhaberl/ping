---
id: F032
title: Toolbar and summary layout
status: done
phase: P08
tags: [gui]
decisions: [ADR-009, ADR-002]
files: [crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/summary.rs, docs/spec.md, README.md]
---

## Goal
Three top rows: add and global actions with Settings, the summary filters with a state-colored active frame, and a search field with icon and clear, a Freeze order toggle, and counts.

## Requirements

## Acceptance
- Row 1: add field, Add, Add hosts..., and right-aligned Pause all, Resume all, and a new Settings... button. Each button has a tooltip.
- Row 2: the summary bar without the 'Summary:' label. An active filter has a frame and a 15 % fill in its state color, not the selection color. DOWN keeps its 2 px frame when its count is not 0. Zero counts stay dim in their position.
- Row 3: one search field with a painted magnifier and a painted clear button that shows only with text, a focus frame in the accent color, Freeze order as a toggle button with a tooltip, and the shown and selected counts at the right end. Ctrl+F and Esc work as before.
- The GUI ran on this machine in light mode and showed the three rows. All 76 GUI tests pass. Spec 7.1, 7.2 and the README describe it.
