---
id: F011
title: State registry with shapes and colors
status: done
phase: P03
tags: [gui, hmi]
decisions: [ADR-009]
files: [crates/pingtool-gui/src/semantics.rs]
---

## Goal
One registry that gives each state its label, shape, and colors for both themes.

## Requirements
- Spec: docs/spec.md sections 6.1, 6.2. Load the scuq-hmi-semantics skill first.
- Table of 6.1: seven states, label, shape, light and dark color. Order and severity sort key in the registry.
- Draw the shapes with egui::Painter. No icon glyphs.
- A function draws the state cell: shape and label, always both.
- PENDING, PAUSED, STALE, UNRESOLVED never use the UP color.
- Number and time format helpers of 6.2: RTT decimals, '-' for a missing value, relative age.

## Acceptance
- 9 unit tests pass for semantics.rs.
- The registry has one entry for each State at its index, with the label, a shape that no other state has, the two colors of spec 6.1, and the meaning for tooltips.
- Tests make sure that only UP has the UP color, and that the DOWN and DEGRADED colors belong to one state.
- state_cell() always draws the shape and the label. The painter draws all shapes. No icon font.
- gallery() shows all seven state cells and the STALE hatch in the light and the dark theme. A headless egui pass draws it in a test. The GUI shows it in the window until F012.
- NOTE: No person looked at the gallery yet. Start target/debug/pingtool and make sure that the shapes are distinct in both themes.
- The RTT text and the '-' for a missing value are in pingtool-core format.rs (F010), so the CLI uses the same text. semantics.rs has thresholds() and relative_age().
- hmi-semantics, class C2: redundant coding (shape, label, color) pass. Unknown is not OK (PENDING, PAUSED, STALE, UNRESOLVED have their own look, never the UP color) pass. One registry pass.
- Also in this commit: incremental compilation is off for debug builds, because the disk has less than 1 GB of free space.
