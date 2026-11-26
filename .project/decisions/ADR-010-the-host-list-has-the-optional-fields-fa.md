---
id: ADR-010
title: The host list has the optional fields family and paused
status: accepted
date: 2026-11-26
tags: [format, persistence]
superseded_by:
files: [crates/pingtool-core/src/hostfile.rs]
---

## Context
The format of docs/spec.md section 8.3 has 7 fields. It has no field for the address family and no field for the pause. hosts.csv uses this format. Without the two values, a restart changes an IPv6-only host to Any, which resolves to IPv4 first, and resumes a paused host.

## Decision
The host list has two more optional fields at the end: family (any, v4, or v6) and paused (0 or 1). The export writes all 9 fields and a header line. The import accepts 1 to 9 fields. An empty field uses the default.

## Consequences
A file of the spec format with 7 fields imports without a change. A file with 9 fields does not import into a tool that accepts only 7 fields. Import and export (F021) and the README use the 9 fields.
