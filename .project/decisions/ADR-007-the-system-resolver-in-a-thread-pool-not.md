---
id: ADR-007
title: The system resolver in a thread pool, not a pure Rust resolver
status: accepted
date: 2026-11-26
tags: [engine]
superseded_by:
files: [crates/pingtool-core/src/resolver.rs]
---

## Context
The system resolver honors /etc/hosts, NSS, and the Windows name resolution. An async resolver needs a runtime.

## Decision
A pool of 16 threads calls getaddrinfo and getnameinfo through the dns-lookup crate. Results return through a channel.

## Consequences
Lookups block only pool threads. The engine keeps the cache and the retry timers.
