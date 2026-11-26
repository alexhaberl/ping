---
id: F001
title: Cargo workspace with core, gui and cli crates
status: done
phase: P01
tags: [build]
decisions: [ADR-001, ADR-008]
files: [Cargo.toml, .cargo/config.toml, .gitignore, crates/, docs/spec.md]
---

## Goal
A workspace that builds three crates with the dependencies and profiles of the spec.

## Requirements
- Spec: docs/spec.md sections 2.2, 2.3, 9.1, 9.2.
- Crates pingtool-core (lib), pingtool-gui (bin), pingtool-cli (bin) with the module files of 2.2 as stubs.
- Newest release of each crate of 2.3. eframe, egui, egui_extras, egui_plot from one release line. Commit Cargo.lock.
- Release profile and .cargo/config.toml as in 9.1.
- pingtool-gui has cargo features for the renderer; glow is the default on Linux. Set the eframe features explicitly.
- .gitignore has target/. 'pmm done' runs 'git add -A'.
- The gui binary opens an empty eframe window. The cli binary prints its version.

## Acceptance
- cargo build --workspace, cargo fmt --all --check, and cargo clippy --workspace --all-targets -- -D warnings pass with cargo 1.100.0.
- cargo test --workspace passes. The workspace has no tests yet.
- The GUI binary (pingtool) opens an empty window with the glow renderer on aarch64 Linux. ldd shows only libc, libm, libgcc_s, the loader, and the vDSO.
- pingtool-cli prints its version.
- eframe, egui, egui_extras are 0.37.0. egui_plot 0.38.0 is pinned but not yet built; F017 must make sure that it uses egui 0.37.
- A crate manifest lists a dependency only when the crate uses it, because cargo warns about unused dependencies. The workspace manifest pins all versions.
- eframe 0.37 has App::ui(&mut self, ui, frame), not App::update(ctx, frame).
