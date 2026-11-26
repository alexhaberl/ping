---
id: ADR-013
title: dialog.rs is the only place that frames a modal
status: accepted
date: 2026-11-26
tags: [gui]
superseded_by:
files: []
---

## Context
Six egui::Modal call sites drew their own heading and buttons. None had a close button, and Esc or a click outside discarded input silently. An external review asked for one dialog style.

## Decision
crates/pingtool-gui/src/dialog.rs is the only place that frames a modal: frame, backdrop, header with icon, title and close button, scrolling body, fixed footer, and the unsaved-change strip. Dialog code supplies only its body, its footer buttons, and a dirty flag. The dialog tokens are in theme.rs (ADR-011). Dialogs stay centered and keep no position.

## Consequences
A new modal uses dialog::Dialog, never egui::Modal directly. A dirty dialog does not close on Esc, the close button, or a backdrop click without a Save or Discard choice. Form rows use the shared helpers of dialog.rs, so all dialogs align.
