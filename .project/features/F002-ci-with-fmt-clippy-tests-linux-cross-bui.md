---
id: F002
title: CI with fmt, clippy, tests, Linux cross builds and ldd check
status: done
phase: P01
tags: [build, ci]
decisions: [ADR-008]
files: [.github/workflows/ci.yml, .github/workflows/release.yml, .github/workflows/zig.yml, scripts/zig.sh, scripts/check-ldd.sh, docs/spec.md]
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
- The old mlugg/setup-zig step could stall on a mirror until its five-minute timeout. CI and release now prepare one archive per run in .github/workflows/zig.yml. The script checks cached and downloaded archives against the pinned digest, verifies the signature and signed file name on download and checks the digest again in each build.
- The [fork package test](https://github.com/alexhaberl/ping/actions/runs/53066107724) exercised a cold cache. The first mirror timed out, the next supplied a verified archive, and all three Linux and Windows packages passed their checksum checks. Only the packages and their checksum files reached the release inputs. The test did not publish a release.
- The [cache test](https://github.com/alexhaberl/ping/actions/runs/53066715748) reused the archive, rejected a damaged copy before extraction and ran Zig 0.17.1. Checkout, cache, artifact upload and download use Node 24.
