---
id: F043
title: Settings dialog in sections
status: done
phase: P08
tags: [gui]
decisions: [ADR-013]
files: [crates/pingtool-gui/src/dialogs.rs, crates/pingtool-core/src/model.rs, docs/spec.md, README.md, CHANGELOG.md]
---

## Goal
The settings dialog in five sections with units, readable descriptions, Restore defaults, and Apply only after a change.

## Requirements

## Acceptance
Settings dialog in five sections (Probe defaults, State detection, DNS resolution, Appearance, Advanced) on the dialog component. Number fields 114 pt, right-aligned monospace, unit after the field, error frame on a bad value. Segmented controls for theme, density, lookup mode; check boxes for DF, reverse DNS, failed lookup, events file. Hover descriptions; the settings.toml key only with View > Debug. Restore defaults resets the shown values and keeps columns and widths. Apply and save is disabled until a valid change; a dirty dialog asks before Esc/close/backdrop. Validate errors name the label. Tests: sections in order, every number has help and unit, no key without debug, restore keeps columns and widths, the limits test. Screenshots in dark and light checked. README, spec 7.5, CHANGELOG updated.
