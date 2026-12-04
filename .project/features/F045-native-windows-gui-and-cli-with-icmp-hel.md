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

- Linux aarch64 (Debian 13) after the merge on 2026-12-04: pmm check reported no problems, cargo clippy -D warnings had no warnings, and cargo test --workspace passed 310 tests. tests/netns/run-all.sh had 0 failures and 1 skip (loss and delay: no tc). The netns tests did not need a test-router adjustment, and the PR has no such change.

- The receive window is the timeout plus LATE_GRACE (about 11 s at a 1 s timeout). The Windows timeout measurements below cover the roughly 22,000 requests open at once with 2,000 entries that do not receive a reply.

- Fixed in 267b09c: an echo with a result at the send stays in the pending map until its APC runs, or until its receive window plus 10 s. The IPv6 payload size comes from the Information field of the IO_STATUS_BLOCK. GitHub CI run 47381259806 (windows-latest): clippy -D warnings had no warnings, and 290 tests passed with 0 ignored. These include the backend loopback test with 0, 32, and 4096 bytes on IPv4 and IPv6, 2000 IPv4 loopback hosts, 500 IPv6 loopback hosts, and the CLI with 127.0.0.1 and ::1.

- Windows x64 v0.2.2, standard user: 2,000 entries at a 1 s interval and a 1 s timeout targeted one local WSL endpoint that dropped 80,027 echo requests during the 40 s test. All 2,000 entries reached DOWN with "no reply". The released CLI used 66.7% of one core during probing (26.672 CPU seconds in 39.988 seconds) and peaked at 32.6 MiB working set. It exited with code 0 after 50.886 s.
- A release-mode copy of the same commit counted 22,006 concurrent pending Windows ICMP requests in 40 s, with no send errors or resource retries. The count covered submissions returning ERROR_IO_PENDING until their APC was collected.
- Before the shutdown fix, stopping under this load took about 11 s. In the shorter diagnostic run, CancelIoEx returned ERROR_INVALID_HANDLE for both ICMP handles. Closing the handles took 9.76 s after the initial one-second drain, and all pending buffers were then released.

- Windows x64 shutdown fix, standard Windows user token: the 40 s release run with 2,000 entries at a 1 s interval and timeout reported all 2,000 DOWN with "no reply" and zero UP. The local WSL target dropped 80,089 echoes. The CLI exited normally after 42.048 s, down from 50.886 s for v0.2.2. It used 81.2% of one core during probing and peaked at 31.9 MiB working set. A separate instrumented run peaked at 22,008 pending ICMP requests, with no send errors or resource retries. Engine shutdown took 3.3 ms and the process exited after 42.297 s. The engine finishes the event log before returning and leaves Windows ICMP cleanup on the issuing thread.

- Shutdown regression check: 291 tests passed natively on Windows and 311 tests passed on Linux in Docker. Windows workspace Clippy passed with warnings denied.
