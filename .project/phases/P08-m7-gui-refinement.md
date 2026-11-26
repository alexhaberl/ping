---
id: P08
title: M7 GUI refinement
status: in_progress
---

## Goal
Make the GUI compact and consistent from the external review of 2026-11-26: theme tokens, table alignment and column sizing, state emphasis, toolbar, sparkline, detail panel, and event log. The HMI rules of spec 6 and ADR-009 have priority over the review.

## Exit criteria
- F028 to F033 are done.
- Column widths do not change during monitoring.
- 2000 hosts draw within the frame budget of spec 7.6.
- Light and dark themes both pass a grayscale check.

Review items not adopted:
- Short state labels (DEGR., UNRES., PEND.): spec 6.1 keeps one full label per state.
- STALE in amber: amber is the DEGRADED color. STALE stays neutral.
- The review palette for state colors: the spec 6.1 colors stay.
- Headers without units: spec 6.2 requires the unit.
- A frozen State column: the table has no horizontal scroll. Reason is the remainder column.
