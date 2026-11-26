---
id: F002
title: CI with fmt, clippy, tests, Linux cross builds and ldd check
status: done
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
- CI run 45866778214 on main is green: fmt, clippy with -D warnings, tests, and four builds.
- Artifacts: pingtool for x86_64 and aarch64 gnu (glibc 2.28 with cargo zigbuild, about 3.3 MB), pingtool-cli for x86_64 and aarch64 musl (static, about 0.55 MB).
- check-ldd.sh in CI: the aarch64 GUI links only libc, libm, libdl, and libpthread. The musl CLI binaries have no NEEDED entry.
- The self-test in the check job makes sure that check-ldd.sh fails with a wrong list. Local result: exit status 1.
- In the first run, one job stopped in mlugg/setup-zig for more than 15 minutes. A run of only that job again passed. The jobs now have time limits: 30 min for check, 45 min for build, 5 min for setup-zig.
- The time limits are in commit d04cc83, which is not pushed yet.
