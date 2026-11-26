---
id: F036
title: New logo: SVG, PNG, and window icon
status: done
phase: P07
tags: [build, gui]
decisions: []
files: [packaging/pingtool.svg, packaging/pingtool.png, packaging/install.sh, scripts/package.sh, scripts/render-icon.py, crates/pingtool-gui/src/app.rs, crates/pingtool-gui/src/theme.rs, README.md, docs/spec.md]
---

## Goal
Replace the ring logo with the new logo: an open blue arc, a blue center dot, and a teal dot in the gap. Ship it as SVG and 256 px PNG, and use it as the window icon.

## Requirements

## Acceptance
- packaging/pingtool.svg is the new logo: open blue arc (#3678F5), blue center dot, teal dot (#36D6B0) in the gap.
- scripts/render-icon.py draws the same shapes with Pillow (16x supersampling) and wrote packaging/pingtool.png, 256 x 256 RGBA. It matches the SVG.
- The window icon app::icon draws the same shapes at 128 x 128 with 4x4 samples, without a new dependency. Test icon_has_the_parts_of_the_logo checks the dots, the arc, the gap, and the alpha. theme.rs holds ICON and ICON_DOT. No state uses the blue (test).
- install.sh also installs the SVG to share/icons/hicolor/scalable/apps, and package.sh puts it in the tar.gz. An install into a temporary home put both icons in place, and desktop-file-validate reported no problem.
- README and spec 9.3 list the SVG.
