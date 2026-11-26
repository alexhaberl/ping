---
id: F022
title: ICMP errors from the error queue and raw sockets
status: planned
phase: P05
tags: [engine, linux]
decisions: [ADR-005]
files: [crates/pingtool-core/src/backend/linux.rs, crates/pingtool-core/src/packet.rs, crates/pingtool-core/src/engine.rs]
---

## Goal
A probe that gets an ICMP error is lost at once, with the reason.

## Requirements
- Spec: docs/spec.md sections 4.5 (error queue, raw, error texts), 5.2.
- Datagram: on POLLERR read MSG_ERRQUEUE; sock_extended_err gives type, code, sender. Read the sequence number from the embedded request.
- Raw IPv4: types 3 and 11 with the embedded original packet. Match the same way.
- Error texts as ping uses them, with 'from <sender>'. Stored in last_error and reason.

## Acceptance
- Unit tests with captured error-queue messages and raw packets.
- The netns unreachable test of the netns feature shows DOWN with an ICMP reason.
