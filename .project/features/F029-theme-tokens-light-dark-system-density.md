---
id: F029
title: Theme tokens, light/dark/system, density
status: done
phase: P08
tags: [gui]
decisions: [ADR-011, ADR-009]
files: [crates/pingtool-gui/src/theme.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/main.rs, crates/pingtool-gui/src/summary.rs, crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/table.rs, crates/pingtool-core/src/model.rs, crates/pingtool-core/src/config.rs, docs/spec.md, README.md]
---

## Goal
Apply theme tokens from theme.rs, with a theme setting (system, light, dark) and a density setting (compact 20, normal 23, comfortable 27 px rows).

## Requirements

## Acceptance
- theme.rs holds the surface, text, border and accent tokens for dark and light, the radii, strokes, margins, field widths, and the row height per density. It has no state color (test the_palettes_use_no_state_color).
- A test fails if a module other than theme.rs or semantics.rs has a Color32 literal.
- settings.toml has ui.theme (system, light, dark) and ui.density (compact 20, normal 23, comfortable 27 points), with defaults for old files. The settings round trip covers both. View menu and Settings dialog set them. A change applies at once without a restart.
- summary.rs and the app frames use the tokens. The table row height comes from the density.
- On this machine the GUI ran with 45 hosts in dark/normal and light/compact: the themes and the row heights were applied. Spec 3.4 and the README list the keys.
