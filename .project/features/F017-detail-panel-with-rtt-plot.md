---
id: F017
title: Detail panel with RTT plot
status: done
phase: P04
tags: [gui]
decisions: [ADR-002, ADR-009]
files: [crates/pingtool-gui/src/detail.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/Cargo.toml]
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
- 4 unit tests pass for detail.rs. 49 tests pass for pingtool-gui.
- The panel shows the first selected host in the order of the table: target, label, state cell with the age (local time with the UTC offset in the tooltip), reason, meaning, thresholds, address, reverse name, RTT, Avg 10, min / avg / max, jitter, loss, sent, received, lost, late, reply TTL, and the configuration.
- With more than one selected host, the panel says so and shows the first.
- egui_plot 0.38 with egui 0.37 (cargo tree: one egui version). The plot has the RTT history of up to 600 probes. The line breaks at each lost probe. Lost probes are filled squares at the top in the DOWN color, the shape of DOWN. Axes: 'RTT (ms)' and 'Seconds before now'. The tooltip gives the age and the RTT, or 'lost'.
- The plot follows the host: each snapshot gives a new DetailSnapshot (engine test select_gives_the_history_of_one_host from F009). A selection change sends Command::Select (F013).
- With old data the state cell shows STALE and the panel says that the plot is old.
- The panel can be hidden and shown with View, Detail panel (F012).
- NOTE: No person looked at the panel and the plot yet. They need a click on a row.
