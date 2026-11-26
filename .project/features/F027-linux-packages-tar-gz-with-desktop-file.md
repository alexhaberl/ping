---
id: F027
title: Linux packages: tar.gz with desktop file and icon
status: planned
phase: P07
tags: [build]
decisions: [ADR-008]
files: [packaging/, .github/workflows/release.yml]
---

## Goal
A release artifact that a user unpacks and starts.

## Requirements
- Spec: docs/spec.md section 9.3.
- tar.gz per architecture with the GUI binary, the static CLI binary, a .desktop file, a 256 px PNG icon, and the README.
- Built by a release workflow on a tag. AppImage is optional and not part of this feature.

## Acceptance
- Clean install on Debian 12, Ubuntu 22.04, and current Fedora: the GUI starts and pings.
