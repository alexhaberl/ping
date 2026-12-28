---
id: F046
title: Native macOS GUI and CLI with ICMP datagram sockets
status: in_progress
phase: P09
tags: [engine, macos, build]
decisions: []
files: [crates/pingtool-core/, crates/pingtool-cli/, crates/pingtool-gui/, scripts/, packaging/, README.md, CHANGELOG.md, docs/, .github/workflows/, tests/macos/]
---

## Goal
Support macOS with the shared engine, a Darwin ICMP datagram backend and the existing user interface.

## Requirements
M8.1: unprivileged dual-stack sockets. M8.2: CLI and ICMP semantics. M8.3: Metal GUI and app bundle. M8.4: measure 2000 entries on loopback and on a controlled silent target, including shutdown. M8.5: test one ad hoc signed universal ZIP on both architectures, update CI, release packaging and docs.

## Acceptance
