---
id: F046
title: Native macOS GUI and CLI with ICMP datagram sockets
status: done
phase: P09
tags: [engine, macos, build]
decisions: []
files: [crates/pingtool-core/, crates/pingtool-cli/, crates/pingtool-gui/, scripts/, packaging/, README.md, CHANGELOG.md, docs/, .github/workflows/, tests/macos/]
---

## Goal
Support macOS with the shared engine, a Darwin ICMP datagram backend and the existing user interface.

## Requirements
M8.1: unprivileged dual-stack sockets. M8.2: CLI and ICMP semantics. M8.3: Metal GUI and app bundle. M8.4: measure 2000 entries on loopback and on a controlled silent target, including shutdown. M8.5: test one ad hoc signed universal ZIP on both architectures, update CI, release packaging and docs.

## Acceptance
- Intel Mac, macOS 26.7.5, fce12a9. All 293 workspace tests passed with no elevated rights. The account belonged to the admin group. The test did not require sudo or a change to the network settings. The IPv6 test ran with 500 entries spread over 2.3 s, below the system ICMPv6 rate limit. At 1 s the kernel rate-limit counter rose and replies were lost.
- Both executables in the local test ZIP passed the arm64 and x86_64 slice and signature checks. The ZIP checksum matched after transfer. The CLI and the app opened from the user's Applications folder reached both loopbacks and a LAN peer. AppKit returned the same icon for the bundle and the running app. All three initial events reached CSV after the GUI startup fix. The app read the saved hosts file and left it unchanged.
- The GUI sorted 2000 rows by RTT and logged all 2000 initial UP transitions. Over 61 frames, the mean was 3.71 ms and the maximum was 6.95 ms. On 100 loopback probes per tool, pingtool averaged 0.155 ms and the system ping averaged 0.169 ms.
- The isolated release benchmarks used 2000 IPv4 entries on 127.0.0.1 at 1 s. In three 12 s runs all were UP after 1.05 s with zero losses, p99 send deviation at most 1.5 ms, peak RSS 13.4 MB and CPU 28.2%, 29.2%, 29.3% of one core. This exceeds the 5% goal. The system accounted for about 81% of process CPU time. In a separate comparison, switching from poll to kqueue gave no consistent reduction, so the build keeps poll.
- With 2000 entries on one silent loopback address, a 1 s interval and timeout, all were DOWN with reason "no reply" in a 40 s run. There were no replies, send errors or retries. Up to 2014 probes were active, with a separate peak of 20016 expired probes retained for late replies. CPU was 27.69% of one core, peak RSS 26.4 MiB, p99 send deviation at most 1.4 ms and engine shutdown 4.55 ms.
- Windows x64 passed 291 tests and Linux x86_64 in Docker passed 312 tests. Clippy passed for both plus the two Darwin targets. All four Linux network namespace tests passed in CI.
- [Fork CI on fd177b0](https://github.com/alexhaberl/ping/actions/runs/52311677202) passed all nine jobs. The [Apple silicon job](https://github.com/alexhaberl/ping/actions/runs/52311677202/job/161831634349) and [Intel job](https://github.com/alexhaberl/ping/actions/runs/52311677202/job/161901133175) ran natively on macOS 26.7.3. Each passed 293 tests and Clippy with warnings denied.
- Both jobs verified the same universal ZIP (SHA-256 `dd0842c6cee4891f6ffc55b361517f4e7e7535020efc5d852893ff2cfdfa799c`), its ad hoc signatures and both slices of each executable. The packaged CLI reported 127.0.0.1 and ::1 UP. The GUI rendered 2000 rows sorted by RTT and logged all 2000 initial UP transitions exactly once.
- Three 12 s runs at a 1 s interval on each runner reached 2000 UP within 1.12 s with zero reported losses. Median CPU was 8.8% of one core on Apple silicon and 17.3% on Intel. The 5% CPU goal was missed and p99 send deviation exceeded the 2 ms target in some runs. Mean frame time was below 3 ms on both runners, with two frames above 8 ms on each.
- On both runners the 40 s test with 2000 entries on an unassigned loopback address reached 2000 DOWN with "no reply", zero replies, zero send errors and zero retries. Peak active requests were 2225 on Apple silicon and 2087 on Intel. Engine shutdown took 0.907 ms and 3.406 ms respectively.
