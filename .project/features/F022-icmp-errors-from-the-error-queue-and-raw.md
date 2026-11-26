---
id: F022
title: ICMP errors from the error queue and raw sockets
status: done
phase: P05
tags: [engine, linux]
decisions: [ADR-005]
files: [crates/pingtool-core/src/backend/linux.rs, crates/pingtool-core/src/backend/mod.rs, crates/pingtool-core/src/engine.rs, tests/netns/unreachable.sh]
---

## Goal
A probe that gets an ICMP error is lost at once, with the reason.

## Requirements
- Spec: docs/spec.md sections 4.5 (error queue, raw, error texts), 5.2.
- Datagram: on POLLERR read MSG_ERRQUEUE; sock_extended_err gives type, code, sender. Read the sequence number from the embedded request.
- Raw IPv4: types 3 and 11 with the embedded original packet. Match the same way.
- Error texts as ping uses them, with 'from <sender>'. Stored in last_error and reason.

## Acceptance
- 5 new unit tests pass for the Linux backend, with captured error-queue messages (sock_extended_err and the sender address) and a raw IPv4 error packet.
- Datagram sockets: IP_RECVERR and IPV6_RECVERR are on. On POLLERR the backend reads MSG_ERRQUEUE: the destination from the message name, the sequence number from the embedded echo request, type and code, and the sender after the struct. A local EMSGSIZE gives 'Frag needed and DF set (local MTU n)'.
- Raw sockets: ICMP types 3 and 11 (and the ICMPv6 errors) with the embedded original packet give the error. An error for the echo request of another process (other identifier) is ignored.
- The error text is that of ping with 'from <sender>'. It is the reason of DOWN and the last_error of the host. BackendEvent::Error has an Arc<str> text now.
- tests/netns/unreachable.sh, no root, user and network namespaces, a second namespace as router. Real kernel, 2 runs in sequence, exit status 0:
  - prohibit route: DOWN 'Packet filtered from 10.9.0.2'
  - unreachable route: DOWN 'Destination Host Unreachable from 10.9.0.2'
  - TTL 1: DOWN 'Time to live exceeded from 10.9.0.2'
- Found in the test: Linux limits ICMP errors to one source host to about 1 for each second (net.ipv4.route.error_cost, not in a network namespace), and a time-exceeded error with icmp_ratelimit 0 sets the token count to 0. The script uses one host for each run, a pause of 5 s, and the TTL case last.
- NOTE: In a real network the same limits apply. With many unreachable hosts behind one router, some probes get no error and show 'no reply'. The state is DOWN in both cases.
- The network of this VM sends no ICMP errors, also not to the ping command. Only the namespace test shows the errors.
- The crate also compiles for aarch64-unknown-linux-musl.
