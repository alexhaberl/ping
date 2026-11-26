---
id: F028
title: README and CHANGELOG
status: done
phase: P07
tags: [docs]
decisions: []
files: [README.md, CHANGELOG.md, docs/]
---

## Goal
A user can install, permit ICMP, and use pingtool from the README alone.

## Requirements
- Load the scuq-scraibe skill first.
- README: purpose, install, ICMP permission (spec 8.1), GUI overview, states and their meaning, host file format, CLI, file locations, limits.
- CHANGELOG for the first release.

## Acceptance
- README.md: purpose, usage, install (install.sh, --system, PATH step), ICMP permission (the two ways of spec 8.1), GUI overview with the parts of the window and the keys, the states with shape and meaning, pingtool-cli, options, all keys of settings.toml with defaults and limits, exit status, files with paths, host list format with the fields family and paused (ADR-010), examples, caveats, build, tests.
- CHANGELOG.md in the format of Keep a Changelog, with the Added entries of the first release under Unreleased.
- Check with a reader: a new agent read only the README, installed the package into an empty home directory, and ran each example (CLI run, table, bench, GUI with --hosts). All steps worked, and the agent answered 'yes' to: can a reader install and run pingtool from the README alone.
- The reader found gaps, which this commit fixes: the PATH step, which output goes to stdout and which to stderr, --count is necessary for bench, a sample of the table, UTC times in the diagnostic messages.
- The table example was run, and its output matches the sample.
- ste-lint: 2 findings left, both exempt: 'Delete' is the name of a key, and 'are ignored' is the text of a comment in the example host list.
- Doc-Draft: scraibe/0.2
