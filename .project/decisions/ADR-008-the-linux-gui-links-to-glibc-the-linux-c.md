---
id: ADR-008
title: The Linux GUI links to glibc, the Linux CLI is static musl
status: accepted
date: 2026-11-26
tags: [build]
superseded_by:
files: [Cargo.toml, .cargo/config.toml]
---

## Context
A GUI must load the OpenGL driver and display libraries of the system at run time. A static musl binary cannot load glibc libraries.

## Decision
Build the GUI for *-unknown-linux-gnu with a dynamic link to glibc only (zigbuild against glibc 2.28 for releases). Build the CLI for *-unknown-linux-musl, fully static.

## Consequences
No GUI dependency may add a link-time system library. The CI ldd check enforces the list of spec 9.1. File dialogs use rfd with the xdg-portal feature, not GTK.
