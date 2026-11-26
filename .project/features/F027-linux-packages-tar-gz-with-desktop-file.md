---
id: F027
title: Linux packages: tar.gz with desktop file and icon
status: in_progress
phase: P07
tags: [build]
decisions: [ADR-008]
files: [packaging/, scripts/package.sh, .github/workflows/release.yml]
---

## Goal
A release artifact that a user unpacks and starts.

## Requirements
- Spec: docs/spec.md section 9.3.
- tar.gz per architecture with the GUI binary, the static CLI binary, a .desktop file, a 256 px PNG icon, and the README.
- Built by a release workflow on a tag. AppImage is optional and not part of this feature.

## Acceptance
- Clean install on Debian 12, Ubuntu 22.04, and current Fedora: the GUI starts and pings.
- Done on this machine (Debian 13, aarch64, glibc 2.41):
  - scripts/package.sh makes pingtool-VERSION-linux-ARCH.tar.gz and a .sha256 file. Content: pingtool, pingtool-cli (static musl), install.sh, pingtool.desktop, pingtool.png (256 px), README.md, and CHANGELOG.md when it exists. Owner 0:0 in the archive.
  - Unpack and ./install.sh into a temporary home: the binaries go to ~/.local/bin, the icon to ~/.local/share/icons/hicolor/256x256/apps, the .desktop file with the full Exec path to ~/.local/share/applications. desktop-file-validate reports no problem.
  - The installed pingtool-cli pinged 127.0.0.1 and ::1 (UP). The installed pingtool started, pinged, and stopped normally.
  - .github/workflows/release.yml: on a tag v*, it builds for x86_64 and aarch64 (GUI with glibc 2.28 through zigbuild, CLI static musl), runs check-ldd.sh, makes the packages, and makes a GitHub release with them.
- Open: a clean install on Debian 12, Ubuntu 22.04, and current Fedora. The local build needs GLIBC_2.39, because this machine has no zig. The release build with glibc 2.28 is for older systems. Container images for the three systems need more disk space than this machine has (about 900 MB free). The release workflow has not run, because nothing is pushed.
- No license files are in the package. The workspace says MIT OR Apache-2.0, but the repository has no license texts.
