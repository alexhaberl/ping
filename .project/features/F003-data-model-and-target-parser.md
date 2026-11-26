---
id: F003
title: Data model and target parser
status: done
phase: P02
tags: [engine]
decisions: [ADR-001]
files: [crates/pingtool-core/src/model.rs, crates/pingtool-core/src/target.rs]
---

## Goal
The types of the data model, and a parser that expands a target text into single targets.

## Requirements
- Spec: docs/spec.md sections 3.1, 3.2, 3.4, 8.3 (target forms and limits), 10.1.
- HostId, HostConfig, HostConfigWithoutId, HostPatch, Family, Settings with the defaults and limits of 3.2 and 3.4.
- Settings implements serde for settings.toml. Out-of-range values are clamped or rejected with a clear error.
- Targets: IPv4, IPv6, hostname, range a.b.c.d-a.b.c.e and a.b.c.d-e, CIDR.
- IPv4 prefixes /30 and shorter exclude network and broadcast. More than 65 536 targets is an error. IPv6 shorter than /112 is an error.

## Acceptance
- 26 unit tests pass: 9 for the model (defaults, limits, HostPatch, settings.toml round trip, missing keys) and 17 for the target parser.
- Target tests cover address, hostname, both range forms, CIDR for IPv4 and IPv6, the limit of 65536 targets, the IPv6 /112 limit, and each error.
- validate() rejects a value outside its limits and names the field. A failed HostPatch does not change the HostConfig.
- Not in this feature: errors with line numbers. They belong to hostfile.rs (F016).
