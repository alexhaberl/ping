---
id: F017
title: Detail panel with RTT plot
status: planned
phase: P04
tags: [gui]
decisions: [ADR-002, ADR-009]
files: [crates/pingtool-gui/src/detail.rs, crates/pingtool-gui/src/app.rs]
---

## Goal
The right panel shows everything about one host.

## Requirements
- Spec: docs/spec.md section 7.4.
- Target, label, address, reverse name, state with reason, all counters, configuration.
- egui_plot with up to 600 probes from DetailSnapshot. Lost probes are markers at the top in the DOWN color from the registry.
- A selection change sends Command::Select. With many selected hosts, show the first.
- The plot axis gives the unit (ms).

## Acceptance
- The plot follows a running host, and lost probes show as markers.
- The panel can be hidden and shown (View menu).
