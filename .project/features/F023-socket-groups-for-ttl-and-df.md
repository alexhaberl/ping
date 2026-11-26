---
id: F023
title: Socket groups for TTL and DF
status: planned
phase: P05
tags: [engine, linux]
decisions: [ADR-004]
files: [crates/pingtool-core/src/backend/linux.rs, crates/pingtool-core/src/backend/mod.rs]
---

## Goal
Per-host TTL and DF work without a socket per host.

## Requirements
- Spec: docs/spec.md section 4.5 (socket groups, IP_MTU_DISCOVER).
- One socket per (family, ttl, dont_fragment) in use. Open on first use, close when no host uses it.
- ppoll covers all sockets. DF is ignored for IPv6.

## Acceptance
- A host with TTL 1 to a far address gives 'Time to live exceeded'.
- A host with DF and a payload over the MTU gives 'Frag needed and DF set' or a local error reason.
- An edit of the TTL moves the host to another socket and closes the unused one.
