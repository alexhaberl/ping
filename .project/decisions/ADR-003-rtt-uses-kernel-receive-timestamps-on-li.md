---
id: ADR-003
title: RTT uses kernel receive timestamps on Linux
status: accepted
date: 2026-11-26
tags: [engine, linux]
superseded_by:
files: [crates/pingtool-core/src/backend/linux.rs]
---

## Context
A slow loop pass or a slow GUI frame must not change the measured RTT.

## Decision
RTT is the SCM_TIMESTAMPNS receive time minus the CLOCK_REALTIME send time written directly before sendto.

## Consequences
A wall-clock step gives a wrong sample. Drop an RTT that is negative or above 60 s and count diag.clock_step.
