---
id: ADR-004
title: One socket per (family, ttl, dont_fragment), not per host
status: accepted
date: 2026-11-26
tags: [engine, linux]
superseded_by:
files: [crates/pingtool-core/src/backend/]
---

## Context
TTL and DF are socket options. Per-host sockets do not scale to 2000 hosts.

## Decision
The backend keeps one socket for each (family, ttl, dont_fragment) combination in use and closes it when no host uses it.

## Consequences
Replies are matched to hosts by (IpAddr, seq) and the payload token, not by socket. M1 uses one socket per family; the groups arrive in M4.
