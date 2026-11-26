---
id: F024
title: IPv6 complete
status: planned
phase: P05
tags: [engine]
decisions: [ADR-005]
files: [crates/pingtool-core/src/backend/linux.rs, crates/pingtool-core/src/packet.rs, crates/pingtool-core/src/target.rs]
---

## Goal
IPv6 hosts work like IPv4 hosts.

## Requirements
- Spec: docs/spec.md sections 4.5, 8.3.
- IPV6_RECVHOPLIMIT, IPV6_RECVERR, IPV6_UNICAST_HOPS; ICMPv6 error mapping.
- If only the IPv6 socket fails, IPv6 hosts are UNRESOLVED with the reason.
- Family V6 and Any resolve as in 3.2. Link-local addresses with a scope id work or give a clear error.

## Acceptance
- ::1 and a name with only an AAAA record are UP. The loopback test also runs for ::1.
