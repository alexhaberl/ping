---
id: F038
title: Event panel collapsed by default
status: done
phase: P08
tags: [gui]
decisions: []
files: [crates/pingtool-gui/src/eventlog.rs, crates/pingtool-gui/src/app.rs, docs/spec.md, README.md]
---

## Goal
The event panel starts collapsed and then takes only the height of its title line.

## Requirements

## Acceptance
- The event panel starts collapsed: one line with the count and the last change to DOWN, UNRESOLVED or STALE. Collapsed, the bottom panel is not resizable and takes only that line, so the table gets the height.
- A click on the title opens it as a resizable panel of 160 points at the start (theme::HEIGHT_EVENTS), with the filters and the list. A second click collapses it.
- Test a_collapsed_panel_shows_only_its_title. On this machine the GUI showed the one-line panel under the table.
- Spec 7.1 and the README describe it.
