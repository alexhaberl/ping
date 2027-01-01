---
id: F027
title: Linux packages: tar.gz with desktop file and icon
status: done
phase: P07
tags: [build]
decisions: [ADR-008]
files: [packaging/, scripts/package.sh, .github/workflows/release.yml, .github/workflows/ci.yml, tests/linux/, README.md]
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
- No license files are in the package. The workspace says MIT OR Apache-2.0, but the repository has no license texts.
- Release v0.1.0 (https://github.com/scuq/ping/releases/tag/v0.1.0), release workflow run 45878513251: packages for x86_64 and aarch64 with .sha256 files. The GUI of the release needs GLIBC_2.28 at most and links only libc, libm, libpthread, and libdl (check-ldd.sh passed).
- The aarch64 package of the release, in clean containers (images pulled for the test and deleted after it): Debian 12 (glibc 2.36), Ubuntu 22.04 (glibc 2.35), Fedora 45 (glibc 2.44). In each: sha256 OK on the host, unpack, ./install.sh to /root/.local, 'pingtool --version' runs (the dynamic loader finds all libraries), and the installed pingtool-cli pinged 127.0.0.1 (UP) with a datagram socket.
- The release GUI opened its window and pinged on this machine (Debian 13, aarch64).
- [Linux package tests](https://github.com/alexhaberl/ping/actions/runs/53062257973) on native [x86_64](https://github.com/alexhaberl/ping/actions/runs/53062257973/job/164311093683) and [aarch64](https://github.com/alexhaberl/ping/actions/runs/53062257973/job/164311093704) runners passed on Debian 12, Ubuntu 22.04 and Fedora 45. The fork tested the CI builds and the published v0.2.3 archives, for 12 clean installs in total.
- Each test checked the archive checksum, ran install.sh as a regular user in a fresh home, validated the desktop entry and checked both icons. The installed CLI and GUI each reported 127.0.0.1 and ::1 as UP. The GUI rendered a screenshot under Xvfb with Mesa and closed normally.
- The linux-package jobs in .github/workflows/ci.yml use the existing build artifacts. To check a release locally, put the .sha256 file beside the archive and run sh tests/linux/run.sh PATH_TO_ARCHIVE on the matching Linux architecture.
