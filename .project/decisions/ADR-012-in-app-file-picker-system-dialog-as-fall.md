---
id: ADR-012
title: In-app file picker, system dialog as fallback
status: accepted
date: 2026-11-26
tags: [gui, build]
superseded_by:
files: [crates/pingtool-gui/src/filepicker.rs]
---

## Context
Import and export used the file dialog of the desktop through rfd and the xdg portal (ADR-008). It does not have the look of the GUI, and on a desktop without a portal it does not open.

## Decision
Import and export open filepicker.rs, a modal file picker in the GUI style with theme tokens. It has a path field, Up and Home, folders first, a filter for host lists, hidden files, keys, and a second click to replace a file. Its button 'System dialog...' opens the rfd portal dialog for bookmarks, network folders, and sandboxed installs. ADR-008 stays: rfd keeps the xdg-portal feature, not GTK.

## Consequences
The picker reads a folder only on a change, never per frame. A new file dialog uses filepicker.rs. rfd stays a dependency for the fallback.
