---
id: P01
title: M0 Workspace and CI
status: in_progress
---

## Goal
A Cargo workspace with three crates that builds for all Linux targets, and a CI that guards it.

## Exit criteria
- CI runs fmt, clippy with -D warnings, and the tests.
- CI builds the Linux GUI (gnu) and the Linux CLI (musl) for x86_64 and aarch64.
- The ldd check of spec 9.1 passes for the GUI binary.
