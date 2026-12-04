---
id: F045
title: Native Windows GUI and CLI with ICMP Helper
status: in_progress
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
- The Windows evidence above comes from the contributor of PR #1. It is not repeated here, and the Windows CI job has not run yet.
- Linux aarch64 (Debian 13) after the merge on 2026-12-04: pmm check reported no problems, cargo clippy -D warnings had no warnings, and cargo test --workspace passed 310 tests. tests/netns/run-all.sh had 0 failures and 1 skip (loss and delay: no tc). The netns tests did not need a test-router adjustment, and the PR has no such change.
- Open: in windows.rs, an echo that completes at once or returns IP_REQ_TIMED_OUT drops its reply buffer and APC context. An APC that runs after that uses freed memory. Keep each submitted echo in the pending map until its APC runs.
- Open: receive_window is timeout + LATE_GRACE (about 11 s), so 2000 hosts that do not answer keep about 22000 requests open. Spec 4.6 and the P06 exit criterion need a test on Windows with 2000 unreachable hosts (for example 192.0.2.0/24), with memory, CPU, and any limit of the API.
- Open: the IPv6 reply payload is sliced to the request length instead of the received data size.
- Fixed in 267b09c: an echo with a result at the send stays in the pending map until its APC runs, or until its receive window plus 10 s. The IPv6 payload size comes from the Information field of the IO_STATUS_BLOCK. GitHub CI run 47381259806 (windows-latest): clippy -D warnings had no warnings, and 290 tests passed with 0 ignored. These include the backend loopback test with 0, 32, and 4096 bytes on IPv4 and IPv6, 2000 IPv4 loopback hosts, 500 IPv6 loopback hosts, and the CLI with 127.0.0.1 and ::1.
- Still open: the test on Windows with 2000 hosts that do not answer (spec 4.6, P06 exit criterion).
