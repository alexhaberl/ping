---
id: F025
title: Continuous resolve with address-change events
status: done
phase: P05
tags: [engine]
decisions: [ADR-007]
files: [crates/pingtool-core/src/engine.rs, crates/pingtool-core/src/engine/tests.rs]
---

## Goal
A host follows a name whose address changes.

## Requirements
- Spec: docs/spec.md sections 3.4 (resolve.*), 4.7, 4.9.
- With resolve.mode continuous, re-resolve after refresh_s. On a change: write an event, keep the counters, use the new address for the next probe.
- Retry a failed resolve after retry_s.

## Acceptance
- 5 new engine tests pass, 3 runs in sequence. They use a lookup table that the test changes and the resolver threads.
- Mode continuous: the engine looks up a name again after refresh_s. When the address changes, the engine writes one event (state before = state after) with the reason 'Address changed from 192.0.2.1 to 192.0.2.2', keeps the counters, and sends the next probes to the new address. The reverse name is looked up again.
- Mode once: no lookup again (test: 12 s with refresh_s 5).
- A failed lookup is tried again after retry_s, in both modes. The host leaves UNRESOLVED, and its first probe goes out at once (test with retry_s 3).
- SetSettings with a new mode plans or stops the lookups of the names with an address. An address target never gets a lookup.
- Decision of this feature: if a lookup again fails for a host that has an address, the host keeps the address and its probes, and the engine tries again after retry_s. A short fault of DNS does not hide the state of a host that replies. UNRESOLVED comes only when the host has no address.
- The lookups that are due start in the publish pass, at 4 Hz.
- The events file and the event panel get the address change like each other event (F018).
