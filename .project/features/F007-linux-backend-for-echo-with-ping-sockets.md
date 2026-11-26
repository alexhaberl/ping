---
id: F007
title: Linux backend for echo with ping sockets and ppoll
status: done
phase: P02
tags: [engine, linux]
decisions: [ADR-005, ADR-003, ADR-004]
files: [crates/pingtool-core/src/backend/mod.rs, crates/pingtool-core/src/backend/linux.rs, crates/pingtool-core/src/backend/fake.rs]
---

## Goal
Send echo requests and receive replies with kernel timestamps on Linux.

## Requirements
- Spec: docs/spec.md sections 4.5, 8.1. Echo only; ICMP errors and socket groups come in M4.
- trait Backend with wait(deadline, &mut events), send(probe), info(). BackendEvent for a reply. The trait must also fit the Windows model of 4.6.
- Socket selection per family: datagram first, raw on EACCES or EPERM, else StartError::NoIcmpPermission. IPv6 may fail alone.
- Socket options of the table in 4.5. One socket per family for now.
- Send: identifier rules per socket type, send time directly before sendto, EAGAIN retry with diag.send_again, ENETUNREACH and EHOSTUNREACH complete the probe as lost.
- Receive: recvmsg until EAGAIN, SCM_TIMESTAMPNS, reply TTL, raw IPv4 identifier filter, clock-step check.
- A FakeBackend for engine tests lives in backend/mod.rs under cfg(test) or a test-util feature.

## Acceptance
- 13 unit tests pass for the backend: 1 for the info text and 12 for the Linux backend.
- Real ICMP on this machine (datagram sockets, aarch64): 127.0.0.1 and ::1 reply with an RTT under 1 ms from the kernel timestamp, the reply TTL 64, and the token.
- Payload sizes 0, 8, 27, 1400, and 9000 bytes give a reply. The token is present from 28 bytes.
- Socket selection: datagram first, raw after EACCES or EPERM, NoIcmpPermission if no family has a socket. Tested with fake open functions. The netns test is F026.
- One family can fail alone. BackendInfo gives the cause.
- The crate also compiles for aarch64-unknown-linux-musl.
- Added backend/fake.rs (tests only).
- Differences from the spec: wait() takes a timeout, not a deadline. IP_RECVERR is not set yet (F022). One socket for each family sets TTL and DF when a request changes them (socket groups: F023).
