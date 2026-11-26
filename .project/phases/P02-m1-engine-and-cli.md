---
id: P02
title: M1 Engine and CLI
status: planned
---

## Goal
pingtool-core pings 2000 hosts at 1 s on Linux, and pingtool-cli runs it headless.

## Exit criteria
- Unit tests of spec 10.1 pass.
- Loopback test: 2000 hosts are UP within 3 s.
- Engine performance targets of spec 10.3 are met with pingtool-cli bench.
