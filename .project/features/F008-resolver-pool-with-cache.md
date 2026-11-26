---
id: F008
title: Resolver pool with cache
status: planned
phase: P02
tags: [engine]
decisions: [ADR-007]
files: [crates/pingtool-core/src/resolver.rs]
---

## Goal
Forward and reverse lookups that never block the engine thread.

## Requirements
- Spec: docs/spec.md section 4.7. Mode 'once' only; 'continuous' comes in M4.
- 16 threads take Forward(HostId, name, family) and Reverse(IpAddr) jobs from a channel and return results through a second channel.
- Family Any prefers IPv4.
- Cache: forward for resolve.refresh_s, reverse for one hour, failures for resolve.retry_s.
- An IP address literal skips the forward lookup.
- The lookup function is injectable, so tests run without DNS.

## Acceptance
- Unit tests with a fake lookup: cache hit, failure retry after retry_s, family preference, literal skip.
- localhost resolves in a real lookup test.
