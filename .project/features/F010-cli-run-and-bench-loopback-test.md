---
id: F010
title: CLI run and bench, loopback test
status: done
phase: P02
tags: [cli]
decisions: [ADR-002, ADR-005]
files: [crates/pingtool-cli/src/main.rs, crates/pingtool-cli/tests/, crates/pingtool-core/src/hostfile.rs, crates/pingtool-core/src/format.rs, README.md]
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
- 7 integration tests and 2 unit tests pass for pingtool-cli. 168 unit tests pass for pingtool-core.
- Loopback test: 2000 hosts from 127.0.0.1 to 127.0.7.208 are UP within 3 s, with no lost probe (debug build).
- Exit status: 1 for 10 usage errors, 0 for --help and --version. Status 2 needs the netns test (F026).
- Release build on this machine (aarch64, datagram sockets), bench --count 2000 --duration 20:
  - All up after 1.01 s. Sent 40035, lost 0.
  - Send time against the plan: p99 <= 1.0 ms. Target: under 2 ms.
  - CPU 3.7 % of one core. Target: under 5 %.
  - Peak RSS 8.7 MB. Target: under 100 MB.
  - RTT mean 0.006 ms. 'ping -c 100 127.0.0.1' gave 0.039 ms. Difference 0.033 ms. Target: under 0.05 ms.
- Stretch target, bench --count 10000 --duration 8: all up after 1.01 s, lost 0, p99 <= 1.0 ms, CPU 9.8 %, RSS 30.1 MB.
- Added: run --duration, hostfile.rs with the import parser (errors with line numbers, duplicates), format.rs with the RTT and time text, a histogram of the send times in Diag, README.md.
- Open for F016: export of host lists, duplicates against the hosts that the engine has.
- NOTE: The JSON time is UTC. Local time with the UTC offset is F018.
