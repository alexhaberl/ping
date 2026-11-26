---
id: ADR-009
title: semantics.rs is the only place that maps a state to its look
status: accepted
date: 2026-11-26
tags: [gui, hmi]
superseded_by:
files: [crates/pingtool-gui/src/semantics.rs]
---

## Context
The criticality class is C2 operational. A misread state causes a late reaction to an outage. State colors that spread over modules drift apart.

## Decision
pingtool-gui/src/semantics.rs holds the registry: label, shape, light color, dark color for each state. No other module uses a color literal for a state. The state cell always shows shape and label. Shapes are drawn with egui::Painter.

## Consequences
Every view gets the look from the registry. The DOWN and DEGRADED colors are for states only. Load the scuq-hmi-semantics skill before a change of the registry or of a state view.
