---
id: F025
title: Continuous resolve with address-change events
status: planned
phase: P05
tags: [engine]
decisions: [ADR-007]
files: [crates/pingtool-core/src/resolver.rs, crates/pingtool-core/src/engine.rs, crates/pingtool-core/src/events.rs]
---

## Goal
A host follows a name whose address changes.

## Requirements
- Spec: docs/spec.md sections 3.4 (resolve.*), 4.7, 4.9.
- With resolve.mode continuous, re-resolve after refresh_s. On a change: write an event, keep the counters, use the new address for the next probe.
- Retry a failed resolve after retry_s.

## Acceptance
- Engine test with a fake lookup: the address change gives one event, and the counters stay.
