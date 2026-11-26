---
id: F004
title: ICMP and ICMPv6 echo packets with payload token
status: done
phase: P02
tags: [engine]
decisions: [ADR-001]
files: [crates/pingtool-core/src/packet.rs]
---

## Goal
Build echo requests into a reused buffer, and parse replies and embedded error packets.

## Requirements
- Spec: docs/spec.md sections 4.4 (token layout), 4.5 (send, receive), 10.1.
- Echo request type 8 (IPv4) and 128 (IPv6). Internet checksum for raw IPv4.
- Token: magic PTL1, nonce, HostId, epoch, send time, then the byte pattern. Truncate it if payload_len is under 28.
- Parse: ICMP header first (datagram, IPv6) and IP header first (raw IPv4, skip IHL * 4, read the TTL).
- Parse error messages type 3 and 11 with the embedded original packet. M4 uses this.
- No allocation per packet. No panic on a truncated buffer.

## Acceptance
- 17 unit tests pass for packet.rs.
- Checksum: the RFC 1071 vector, a known echo request, the empty buffer, and odd lengths.
- Build and parse for IPv4 and IPv6: layout of the token, truncated token, pattern wrap, reuse of the buffer.
- Raw IPv4 with a header and with IP options. Truncated buffers of each length give an error and no panic.
- Error messages with an embedded echo request for IPv4 (types 3 and 11) and IPv6 (types 1, 2, 3).
- Added: set_send_time() writes the send time directly before the send, and error_text() gives the texts of ping.
