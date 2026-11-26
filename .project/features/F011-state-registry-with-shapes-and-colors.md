---
id: F011
title: State registry with shapes and colors
status: planned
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
- Unit tests: every State has a registry entry, the RTT format rules, '-' for missing.
- A debug view (or screenshot) shows all seven state cells in both themes, readable in grayscale.
