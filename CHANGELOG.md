# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The version numbers follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-11-26

### Added

- The GUI `pingtool` monitors many hosts with ICMP echo for IPv4 and IPv6.
- The command `pingtool-cli run` pings a host list without a GUI and prints a table or one JSON line for each state change.
- The command `pingtool-cli bench` measures the engine with addresses in `127.0.0.0/8`.
- Targets can be addresses, hostnames, IPv4 ranges, and CIDR prefixes.
- Each host has its own interval, timeout, payload size, TTL, DF flag, and address family.
- Each host has one of the states `DOWN`, `DEGRADED`, `UP`, `UNRESOLVED`, `PENDING`, `PAUSED`, and `STALE`, with a label, a shape, and a color.
- An ICMP error gives `DOWN` at once, with the text of the error and its sender.
- The table can sort, filter, select, and show or hide columns, and it shows the last 30 results of each host.
- The detail panel shows all values of one host and a plot of its last 600 results.
- The GUI writes each state change to `events-YYYY-MM-DD.csv`, with the local time and the UTC offset.
- The GUI keeps the host list in `hosts.csv` and the settings in `settings.toml`.
- Import and export of host lists, with the line number of each line with an error.
- In the mode `continuous`, pingtool looks up names again and follows a new address.
- If pingtool cannot open an ICMP socket, it shows the commands that give the permission.
- The Linux package has an install script, a `.desktop` file, and an icon.

[Unreleased]: https://github.com/scuq/ping/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/scuq/ping/releases/tag/v0.1.0
