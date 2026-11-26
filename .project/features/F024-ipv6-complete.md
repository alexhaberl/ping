---
id: F024
title: IPv6 complete
status: done
phase: P05
tags: [engine]
decisions: [ADR-005]
files: [crates/pingtool-core/src/target.rs, crates/pingtool-core/src/engine.rs, crates/pingtool-cli/tests/cli.rs]
---

## Goal
IPv6 hosts work like IPv4 hosts.

## Requirements
- Spec: docs/spec.md sections 4.5, 8.3.
- IPV6_RECVHOPLIMIT, IPV6_RECVERR, IPV6_UNICAST_HOPS; ICMPv6 error mapping.
- If only the IPv6 socket fails, IPv6 hosts are UNRESOLVED with the reason.
- Family V6 and Any resolve as in 3.2. Link-local addresses with a scope id work or give a clear error.

## Acceptance
- 1 new target test and 2 new CLI integration tests pass. Neither CLI test skipped on this machine.
- ::1 and ip6-loopback (a name with only an AAAA record in /etc/hosts) are UP with family Any (CLI test).
- Loopback test for IPv6: IPv6 has one loopback address, so 500 hosts use ::1. All 500 are UP within 3 s, with no lost probe, no foreign reply, and hop limit 64. Each probe has its own sequence number for the address.
- IPV6_RECVHOPLIMIT, IPV6_RECVERR, and IPV6_UNICAST_HOPS are set (F007, F022, F023). The ICMPv6 error texts are in packet::error_text (F004, F022 test with a captured ICMPv6 error).
- If only the IPv6 socket fails, IPv6 hosts are UNRESOLVED with 'No IPv6 ICMP socket: <cause>' (engine test from F009).
- Family V6 and Any: resolver test from F008. With Any, a name with IPv4 and IPv6 uses IPv4.
- Link-local addresses give a clear error. A target in fe80::/10, also with a zone such as fe80::1%eth0, is an error of the parser: 'pingtool does not support link-local addresses (fe80::/10), because they need an interface.' A name that resolves to a link-local address gives UNRESOLVED with the same text.
- Not supported: link-local addresses with a zone. Support needs the interface index in each probe. The README (F028) must name this limit.
- The crate compiles for aarch64-unknown-linux-musl.
