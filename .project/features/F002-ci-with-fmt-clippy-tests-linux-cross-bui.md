---
id: F002
title: CI with fmt, clippy, tests, Linux cross builds and ldd check
status: planned
phase: P01
tags: [build, ci]
decisions: [ADR-008]
files: [.github/workflows/ci.yml, scripts/check-ldd.sh]
---

## Goal
GitHub Actions guards format, lints, tests, and the linkage of the Linux artifacts.

## Requirements
- Spec: docs/spec.md sections 9.1, 11 (M0).
- Jobs: fmt, clippy with -D warnings, tests.
- Build the GUI for x86_64 and aarch64 gnu with cargo zigbuild against glibc 2.28.
- Build the CLI for x86_64 and aarch64 musl.
- scripts/check-ldd.sh fails if the GUI binary links a library that is not on the list of 9.1.
- The Windows artifacts of 9.1 are not built. They belong to the deferred phase M5.

## Acceptance
- CI is green on main and builds the four Linux artifacts.
- check-ldd.sh fails on a binary with an extra library (test it once with a wrong list).
