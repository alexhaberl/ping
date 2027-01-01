---
id: P09
title: M8 macOS port
status: done
---

## Goal
Run the same pingtool GUI and CLI natively on Apple silicon and Intel Macs as a standard user.

## Exit criteria
Both architectures passed the IPv4, IPv6, GUI and 2000-entry reply and timeout checks using the same universal ZIP. Linux and Windows CI also passed. See [F046](../features/F046-native-macos-gui-and-cli-with-icmp-datag.md) for the test results and performance measurements.
