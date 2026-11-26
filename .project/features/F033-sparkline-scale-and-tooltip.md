---
id: F033
title: Sparkline scale and tooltip
status: done
phase: P08
tags: [gui]
decisions: [ADR-009, ADR-002]
files: [crates/pingtool-gui/src/table.rs, crates/pingtool-gui/src/theme.rs, crates/pingtool-gui/src/dialogs.rs, crates/pingtool-gui/src/app.rs, crates/pingtool-core/src/model.rs, docs/spec.md, README.md]
---

## Goal
Token colors, a stable per-row scale or a fixed scale setting, and a tooltip per sample.

## Requirements

## Acceptance
- Reply bars use the theme token spark (muted slate teal, not the UP color; test the_palettes_use_no_state_color). Lost probes are full-height DOWN bars. Unused positions are empty above a faint base line. The newest probe is at the right.
- The scale tops at the next 1-2-5 step at or above the largest RTT (spark_scale, test spark_scale_steps_with_1_2_5), so it changes only when the largest RTT crosses a step.
- ui.spark_scale_ms (0 to 60000, default 0) gives all hosts one fixed scale. It is in settings.toml validation and in the Settings dialog.
- The tooltip shows the probe under the pointer (position, newest, RTT or lost) and the scale. The snapshot has no time or sequence per sample, so the tooltip has none. Only visible rows draw a sparkline (virtual rows).
- The GUI ran on this machine: the bars, the lost bars and the base line showed. Spec 7.3 and 3.4 and the README describe it.
