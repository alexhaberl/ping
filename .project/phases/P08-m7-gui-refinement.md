---
id: P08
title: M7 GUI refinement
status: done
---

## Goal
Make the GUI compact and consistent from the external review of 2026-11-26: theme tokens, table alignment and column sizing, state emphasis, toolbar, sparkline, detail panel, and event log. The HMI rules of spec 6 and ADR-009 have priority over the review.

## Exit criteria
- F028 to F033 are done.
- Column widths do not change during monitoring.
- 2000 hosts draw within the frame budget of spec 10.3, measured as described in 7.6.
- Light and dark themes both pass a grayscale check.

Review items not adopted:
- Short state labels (DEGR., UNRES., PEND.): spec 6.1 keeps one full label per state.
- STALE in amber: amber is the DEGRADED color. STALE stays neutral.
- The review palette for state colors: the spec 6.1 colors stay.
- Headers without units: spec 6.2 requires the unit.
- A frozen State column: the table has no horizontal scroll. Reason is the remainder column.

### Verification

- F028 through F033 are done. The [table tests](https://github.com/alexhaberl/ping/actions/runs/53075193371/job/164351759088) cover 2,000 rows with changing RTT order, counters and states in both themes. They check the painted header positions and the full, unclipped label of each of the seven states.
- The first layout measured thousands of IPv4 strings and took over 16 ms. The table now measures the longest IPv4 literal once and uses the existing monospace IPv4 template for the IP column. A test compares the result with individual measurements.
- The [Linux x86_64 release job](https://github.com/alexhaberl/ping/actions/runs/53075193371/job/164351835635) ran `tests/gui/monitor.py` with Xvfb and software OpenGL. Each theme monitored 2,000 loopback hosts for 20 seconds, sorted by RTT. The log showed all 2,000 hosts as UP and the screenshot check distinguished all seven summary symbols in grayscale in both themes.
- Maximum UI time was 2.41 ms in the light theme (186 frames) and 2.51 ms in the dark theme (178 frames). No frame reached 8 ms. The measurement covers `App::draw`, including the first table layout, and excludes tessellation and GPU work.
