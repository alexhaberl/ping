---
id: F023
title: Socket groups for TTL and DF
status: done
phase: P05
tags: [engine, linux]
decisions: [ADR-004]
files: [crates/pingtool-core/src/backend/linux.rs, tests/netns/unreachable.sh]
---

## Goal
Per-host TTL and DF work without a socket per host.

## Requirements
- Spec: docs/spec.md section 4.5 (socket groups, IP_MTU_DISCOVER).
- One socket per (family, ttl, dont_fragment) in use. Open on first use, close when no host uses it.
- ppoll covers all sockets. DF is ignored for IPv6.

## Acceptance
- 2 new backend tests with real sockets pass. The netns test passes with exit status 0.
- Datagram mode: one socket for each (family, TTL, DF) that a host uses. The first socket of each family has TTL 64 without DF and stays open. A new combination opens a socket at its first send. A socket without a send for 60 s closes (longer than the largest timeout and the time for late replies).
- Test: TTL 64 uses the first socket. TTL 3 with DF opens one socket, and the reply comes on it. A second host with TTL 3 and DF uses the same socket. After 60 s without a send the group socket closes, and the first socket stays. For IPv6 the DF flag does not make a group.
- An edit of the TTL gives the host a new epoch (F009). Its next send uses the socket of the new TTL. The old socket closes when no host sends on it.
- ppoll covers all open sockets.
- Raw mode keeps one socket for each family and changes TTL and DF when a request needs other values. Each raw socket gets all ICMP messages, so groups of raw sockets would give each reply more than once.
- netns test (tests/netns/unreachable.sh), real kernel:
  - TTL 1: DOWN 'Time to live exceeded from 10.9.0.2'.
  - DF with 1400 bytes over a route with MTU 1280: DOWN 'Frag needed and DF set (local)'. The first probe gets the ICMP error of the router. Then the kernel knows the path MTU, and sendto fails with EMSGSIZE. The backend shows EMSGSIZE with DF as 'Frag needed and DF set (local)'.
- The crate compiles for aarch64-unknown-linux-musl.
- Also in this commit: the engine test hostname_resolves_and_gets_probes had a race with the resolver thread (failed once in about 20 runs). It now checks the lookup state before the first loop pass.
