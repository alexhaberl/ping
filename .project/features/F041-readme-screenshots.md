---
id: F041
title: README screenshots
status: done
phase: P08
tags: [docs, gui]
decisions: []
files: [README.md, docs/screenshots/, crates/pingtool-gui/src/main.rs, crates/pingtool-gui/src/app.rs, scripts/screenshots.sh]
---

## Goal
The README shows the GUI in screenshots that the GUI itself takes, so that they have the true colors.

## Requirements

## Acceptance
- The GUI has the hidden options --screenshot FILE (with --quit-after: the renderer writes the window as PPM 1 s before the end) and --select TARGET (selects a host at the start).
- scripts/screenshots.sh runs the GUI three times with 23 demo hosts (loopback UP, TEST-NET DOWN, a .invalid name UNRESOLVED, one PAUSED) in a temporary configuration and writes docs/screenshots/main.png (dark), detail.png (dark, detail panel of fw-edge01), and light.png (light, compact). The colors are those of the renderer, without the stripes of an xwd capture.
- The README shows main.png at the top, light.png with the new lines about View > Theme and View > Density, detail.png after the detail panel text, and the Build section tells how to make the screenshots again.
