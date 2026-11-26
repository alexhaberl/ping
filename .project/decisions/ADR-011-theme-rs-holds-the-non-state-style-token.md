---
id: ADR-011
title: theme.rs holds the non-state style tokens
status: accepted
date: 2026-11-26
tags: [gui, hmi]
superseded_by:
files: [crates/pingtool-gui/src/theme.rs]
---

## Context
Surface colors, spacing, radii, and row heights are literals in app.rs, summary.rs, and table.rs. They drift apart, and light and dark mode cannot be changed together.

## Decision
pingtool-gui/src/theme.rs holds the surface, text, border, and accent tokens for light and dark, the spacing, radii, stroke widths, and the row height per density. State colors stay in semantics.rs (ADR-009). theme.rs has no state color.

## Consequences
No other module uses a color literal. A test enforces it. A new style value goes into theme.rs first.
