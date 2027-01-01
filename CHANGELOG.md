# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The version numbers follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Native macOS GUI and CLI for Apple silicon and Intel. Both use unprivileged ICMP datagram sockets for IPv4 and IPv6. The universal ZIP includes the Metal app with its Dock icon, the CLI and documentation. Both executables are signed ad hoc. A SHA-256 file accompanies the download.

### Changed

- Large CSV host lists load faster in the GUI and CLI. The GUI fits numbered hostnames and IPv6 addresses with fewer text measurements and reuses matching cell layouts within a frame.
- The table sorts RTT values using compact keys, tracks state changes in snapshot order and submits each sparkline's bars together.
- Visible rows share one layout for their text cells. Each cell still clips its contents to the width of its column.
- Each engine update requests a single redraw. The GUI draws each glyph at one horizontal pixel position per size and skips font hinting to speed up the first frame. Text may look slightly softer on low-resolution screens.

### Fixed

- `pingtool.exe` and `pingtool-cli.exe` include the application icon for File Explorer and pinned taskbar shortcuts on Windows.
- The GUI starts the event log before adding the initial hosts. Previously, a fast first reply could appear in the window but be missing from the CSV file.
- The first published snapshot includes the initial hosts. An empty snapshot could previously delay the populated table by one update interval.
- The GUI exit log counts the final draw and any extra layout passes, matching the frame numbers in the timing log.
- The UNRESOLVED symbol uses a drawn question mark so it stays distinct in grayscale when font rendering changes.

## [0.2.3] - 2026-12-04

### Fixed

- On Windows, the GUI and the CLI stop in a short time, also when many requests are open. Before, a stop with 2000 hosts that did not reply took about 11 s. The event log is complete before the program ends.

### Changed

- The Windows build is now tested with 2000 hosts that do not reply: all hosts become `DOWN` with "no reply", with about 22,000 requests open at one time.

## [0.2.2] - 2026-12-04

### Added

- Native Windows x64 builds of the GUI and CLI use the Windows ICMP Helper API for IPv4 and IPv6 with a standard user account. The release has `pingtool-0.2.2-windows-x86_64.zip`.
- Known limit: the Windows build is not yet tested with 2000 hosts that do not reply. It is tested with 2000 loopback hosts.

## [0.2.1] - 2026-11-26

### Changed

- All dialogs have the same frame: a header with an icon, the title, and a close button (a filled square, as on the window frame), a body that scrolls, and a footer that stays visible. The primary button has the accent color.
- Esc, the close button, and a click outside close a dialog. A dialog with unsaved changes asks first: **Discard**, **Keep editing**, or **Save**. **Cancel** discards the changes.
- The update rate of the window is a choice in Settings > Advanced: Auto, 1 Hz, 2 Hz, or 4 Hz (`ui.update_rate`). Auto is 1 Hz in a farglass session (`XDG_SESSION_DESKTOP=farglass` or `XDG_SESSION_TYPE=web`), else 4 Hz. Each redraw costs the farglass host a compare of the whole window. `ui.update_rate` replaces `ui.publish_ms`. An old `ui.publish_ms` in settings.toml is ignored.
- The highlight of a state change redraws at the update rate, not at 4 Hz.
- The settings dialog has five sections. Each number shows its unit after the field, and each label has a description. **Restore defaults** is new. **Apply and save** is available only after a change.

## [0.2.0] - 2026-11-26

### Added

- A light theme, a dark theme, and the option to follow the theme of the system (View > Theme, `ui.theme`).
- Three row heights: compact, normal, and comfortable (View > Density, `ui.density`).
- The optional column "Target / IP" (`target_ip`). It shows an IP target one time. For a name, the tooltip shows the address.
- "Fit column" and "Fit all columns" in the menu of a column header. pingtool keeps the column widths that you set (`ui.column_widths`).
- Up, Down, Page Up, Page Down, Home, and End select another row. With Shift, they extend the selection.
- A row that changes its state is highlighted for 2 s.
- The tooltip of the "Last 30" column shows the result of the probe under the pointer. The setting `ui.spark_scale_ms` gives all hosts the same RTT scale.
- The detail panel has the buttons Pause or Resume, Reset counters, Copy IP, and Remove, and it shows the last 10 state changes of the host. **Pin** keeps the panel open (`ui.detail_pinned`).
- The event panel has column names, a filter for the selected hosts and for the new state, and **Copy** for the shown events as tab-separated text.
- **Remove DOWN hosts (n)** in the top bar and in the Hosts menu removes all hosts in the state `DOWN`. Undo is available for 10 s.
- **Settings...** in the top bar.
- A file picker in the style of pingtool for import and export. **System dialog...** opens the file dialog of the desktop.
- The import reads the target list of the old Windows tool "Ping Tool" and takes the IPv4 address of each line.
- The import reads UTF-16 files and Windows code page files.
- The package installs the icon also as SVG.

### Changed

- A new logo and window icon.
- The table has centered headers, numbers and addresses in a monospace font, and a State column with a fixed width. New values do not change the column widths. In a narrow window, the name columns get smaller, so that the table needs no horizontal scroll bar.
- A `DOWN` row has a red background, and its loss is red. A `DEGRADED` row shows the value at or above its threshold in amber. Zero values are dim.
- The "Last 30" bars use a muted color and a scale in steps of 1, 2, and 5. The scale does not change with each probe.
- The detail panel shows only when a host is selected, so that the table has more space.
- The event panel starts collapsed. Its title shows the number of events and the last change to `DOWN`, `UNRESOLVED`, or `STALE`.
- The filter field has a search icon and a clear button. **Freeze order** is a toggle button.
- The menu of a row has only actions for that row. Its first line names the hosts that it acts on.

### Fixed

- A right click on a row opens the menu on the first click. Before, the first click selected the row, and only the second click opened the menu. The right click does not change the selection.
- The arrow keys do not move the selection in the table while a dialog is open.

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

[Unreleased]: https://github.com/scuq/ping/compare/v0.2.3...HEAD
[0.2.3]: https://github.com/scuq/ping/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/scuq/ping/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/scuq/ping/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/scuq/ping/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/scuq/ping/releases/tag/v0.1.0
