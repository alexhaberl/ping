---
id: ADR-001
title: One engine thread owns all host state, no locks, no async runtime
status: accepted
date: 2026-11-26
tags: [engine]
superseded_by:
files: [crates/pingtool-core/src/]
---

## Context
2000 probes per second need about 1 % of one core. Locks, tasks, and an async runtime add cost and races without a gain.

## Decision
One engine thread owns all host state and uses no locks on it. It uses nonblocking sockets and ppoll. Commands arrive through a crossbeam channel. Do not add tokio, pnet, surge-ping, or a per-host ping crate.

## Consequences
All changes of host state go through Command. Code outside the engine thread never reads host state directly. Blocking work (DNS, file writes) runs on its own threads and returns results through a channel.
