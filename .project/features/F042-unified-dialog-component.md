---
id: F042
title: Unified dialog component
status: done
phase: P08
tags: [gui]
decisions: [ADR-013, ADR-011]
files: [crates/pingtool-gui/src/dialog.rs, crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/filepicker.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/theme.rs, crates/pingtool-gui/src/main.rs, docs/spec.md]
---

## Goal
One dialog component for all modals: header with icon, title and close button, scrolling body, fixed footer, unsaved-change handling.

## Requirements

## Acceptance
dialog.rs frames all six modals (add, edit, settings, start error, file picker, import report): raised surface, border, radius 7, shadow, dimmed backdrop, 38 pt header with painted icon, title and close button, scrolling body, fixed footer with accent primary button. Esc, close button and backdrop close a clean dialog; a dirty dialog (add with text, edit with a changed field) shows Unsaved changes with Discard, Keep editing, Save; Cancel discards. The start error dialog has no close. Tests: header/body/footer render, Esc closes clean, Esc asks when dirty and Esc again keeps editing, a non-closable dialog ignores Esc. Screenshots of add (light), edit, settings and file picker (dark) checked. Dialogs stay centered, no position memory (ADR-013).
