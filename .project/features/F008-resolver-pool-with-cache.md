---
id: F008
title: Resolver pool with cache
status: done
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
- 11 unit tests pass for resolver.rs.
- With a fake lookup: forward lookup, cache hit until refresh_s, failed lookup cached until retry_s, family preference (Any uses IPv4 first), address literal without a lookup, reverse lookup with its cache.
- 50 hosts with the same name give one lookup.
- With the resolver of the operating system: localhost resolves through the pool of 16 threads. A name in .invalid gives the resolver error without the library prefix.
- The engine thread owns the cache. poll() does not wait.
- Mode 'continuous' is F025.
- Also in this commit: debug builds of the dependencies have no debug information. The target directory went from 2.6 GB to 1 GB.
