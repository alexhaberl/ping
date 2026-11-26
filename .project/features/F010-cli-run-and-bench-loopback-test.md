---
id: F010
title: CLI run and bench, loopback test
status: planned
phase: P02
tags: [cli]
decisions: [ADR-002, ADR-005]
files: [crates/pingtool-cli/src/main.rs, crates/pingtool-cli/tests/, README.md]
---

## Goal
A headless front end for servers and tests, and the tool that measures the engine.

## Requirements
- Spec: docs/spec.md sections 8.3 (file format, minimal reader), 8.4, 10.2 (loopback), 10.3.
- run --hosts FILE [--interval MS] [--timeout MS] [--format table|jsonl].
- bench --count N [--interval MS] [--duration S]: N addresses from 127.0.0.1, prints send jitter percentiles, replies per second, process CPU time, peak RSS.
- Exit status 0 normal stop, 1 usage error, 2 no ICMP socket.
- The host file reader of this feature moves to hostfile.rs in the persistence feature of M2.
- README: a short section on the CLI.

## Acceptance
- Loopback integration test: 2000 hosts 127.0.0.1 to 127.0.7.208 are all UP within 3 s.
- bench --count 2000 in a release build: send time p99 under 2 ms, engine CPU under 5 % of one core, RSS under 100 MB.
- Mean RTT differs from 'ping -c 100 127.0.0.1' by under 0.05 ms.
