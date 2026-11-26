---
id: F037
title: Row menu on first right click, global removes in top bar
status: done
phase: P08
tags: [gui]
decisions: []
files: [crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/app.rs, docs/spec.md, README.md]
---

## Goal
A right click opens the row menu at once and does not change the selection. On an unselected row the menu acts on that host only. Remove DOWN hosts moves to the top bar and the Hosts menu.

## Requirements

## Acceptance
- A right click opens the row menu in the same click and does not change the selection, so the detail panel does not open and the menu stays open (test a_right_click_opens_the_menu_at_once_and_keeps_the_selection, with simulated pointer events).
- On a selected row the menu acts on the selection, on another row on that host only (MenuTarget). The first line of the menu names the target or 'n selected hosts'.
- The row menu has only row actions. 'Remove DOWN hosts (n)' is in the top bar and the Hosts menu, disabled with no DOWN host or with old data (test remove_down_removes_every_down_host_and_not_the_selection). 'Remove all n hosts' stays only in the Hosts menu.
- Spec 7.1, 7.3 and the README describe it.
