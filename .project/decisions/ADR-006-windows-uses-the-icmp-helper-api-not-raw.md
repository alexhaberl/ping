---
id: ADR-006
title: Windows uses the ICMP helper API, not raw sockets
status: accepted
date: 2026-11-26
tags: [engine, windows]
superseded_by:
files: [crates/pingtool-core/src/backend/windows.rs]
---

## Context
Raw sockets on Windows need administrator rights.

## Decision
The Windows backend uses IcmpSendEcho2Ex and Icmp6SendEcho2 with APC routines, and SleepEx as the wait.

## Consequences
The Backend trait must fit both models: wait(deadline, events) and send(probe). RTT on Windows is whole milliseconds. Keep OS-specific code behind the Backend trait and cfg(target_os).
