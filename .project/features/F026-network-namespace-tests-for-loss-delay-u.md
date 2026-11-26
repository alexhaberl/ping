---
id: F026
title: Network namespace tests for loss, delay, unreachable and permission
status: planned
phase: P05
tags: [test]
decisions: [ADR-005]
files: [tests/netns/, .github/workflows/ci.yml]
---

## Goal
Integration tests against a real kernel path with known loss and delay.

## Requirements
- Spec: docs/spec.md section 10.2.
- Scripts use unshare -rn, a veth pair, tc netem loss 10% delay 20ms, and write ping_group_range inside the namespace.
- Unreachable: a prohibit route on the peer. Permission: ping_group_range '1 0' and no capability.
- The scripts skip with a clear message if sch_netem or user namespaces are not available. CI loads sch_netem.

## Acceptance
- Loss window is 10 % plus or minus 3 %. RTT is 20 ms plus or minus 1 ms.
- Unreachable gives DOWN with an ICMP reason. Permission gives exit status 2 from pingtool-cli run.
