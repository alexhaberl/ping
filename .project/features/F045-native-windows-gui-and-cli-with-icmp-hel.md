---
id: F045
title: Native Windows GUI and CLI with ICMP Helper
status: done
phase: P06
tags: [engine, windows, build]
decisions: [ADR-006]
files: [crates/pingtool-core/, crates/pingtool-cli/, crates/pingtool-gui/, Cargo.toml, Cargo.lock, README.md, CHANGELOG.md, docs/spec.md, scripts/package-windows.ps1, .github/workflows/ci.yml, .github/workflows/release.yml]
---

## Goal
Run pingtool and pingtool-cli natively on Windows x64 with the shared engine and user-visible behavior.

## Requirements
Use the Windows ICMP Helper API for IPv4 and IPv6. Keep Linux behavior and verify loopback, the 2000 host workload, and Windows GUI and CLI builds.

## Acceptance
- Windows x64, standard user: the packaged CLI reports 127.0.0.1 and ::1 UP. The strict workspace run passed 290 tests, including 2,000 IPv4 hosts and 500 hosts sharing the IPv6 loopback address.
- The GUI from the local release ZIP started the shared engine, rendered a DirectX 12 frame, wrote a screenshot, and exited normally. The archive SHA-256 matched.
- Linux x86_64 in Docker: 310 workspace tests passed, both loopback addresses reported UP, and the strict namespace suite passed all four cases with the local test-router adjustment.
- Windows release benchmark with 2,000 hosts at 1 s for 12 s: all UP after 1.05 s, send deviation p99 at most 1.7 ms, peak working set 12.8 MB, CPU 17.8 percent of one core.
- Follow-up Windows CPU profiling with a standard token: about 91% of engine-thread cycles were inside IcmpSendEcho2Ex. IcmpSendEcho2 took 17.0% of one core in the instrumented build versus 16.4% for IcmpSendEcho2Ex. Direct API probes with events, synchronous calls, explicit source addresses or omitted request options did not remove the send cost. Winsock ICMP datagram creation returned WSAEPROTONOSUPPORT (10043) for IPv4 and IPv6. The original release backend was used for the final three native 12-second runs: 17.8%, 15.3%, 14.7% CPU (median 15.3%), 2,000 hosts UP in 1.01 s, p99 send deviation at most 1.7 ms and zero reported losses in every run.
