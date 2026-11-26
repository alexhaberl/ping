---
id: ADR-005
title: Try the unprivileged datagram ICMP socket first, then raw
status: accepted
date: 2026-11-26
tags: [engine, linux]
superseded_by:
files: [crates/pingtool-core/src/backend/linux.rs]
---

## Context
Most current distributions permit ping sockets through net.ipv4.ping_group_range. A raw socket needs CAP_NET_RAW.

## Decision
For each family, try SOCK_DGRAM with IPPROTO_ICMP. On EACCES or EPERM, try SOCK_RAW. If both fail, return StartError::NoIcmpPermission.

## Consequences
Send and receive code handles two socket types: the kernel sets the identifier on datagram sockets, and raw IPv4 buffers start with the IP header. The GUI shows the fix commands of spec 8.1. The CLI exits with status 2.
