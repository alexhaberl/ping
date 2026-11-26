---
id: F035
title: Remove all DOWN hosts from the row context menu
status: done
phase: P08
tags: [gui]
decisions: []
files: [crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/app.rs, docs/spec.md, README.md]
---

## Goal
A row context menu item removes all hosts in the state DOWN at once, with the count in its text and the undo bar.

## Requirements

## Acceptance
- The row context menu has 'Remove all n DOWN hosts' ('Remove the 1 DOWN host' for one) after Remove, with a tooltip that it acts on every DOWN host, also those not selected or not shown.
- It is disabled when no host is DOWN or when the data is old (STALE), so it never acts on a state that is not current. A host that the user paused in this frame is not removed.
- The removal shows the undo bar of spec 6.3. Test remove_down_removes_every_down_host_and_not_the_selection: 2 DOWN hosts are removed, the selected PAUSED host stays, and Undo adds both again.
- Spec 7.3 and the README describe it.
