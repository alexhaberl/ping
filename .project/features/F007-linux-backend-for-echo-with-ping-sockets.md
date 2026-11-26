---
id: F007
title: Linux backend for echo with ping sockets and ppoll
status: planned
phase: P02
tags: [engine, linux]
decisions: [ADR-005, ADR-003, ADR-004]
files: [crates/pingtool-core/src/backend/mod.rs, crates/pingtool-core/src/backend/linux.rs]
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
- A test pings 127.0.0.1 and ::1 and gets replies with an RTT under 1 ms and a reply TTL.
- With no permitted socket type, start returns NoIcmpPermission (tested in M4 netns; here by a unit test of the selection logic).
