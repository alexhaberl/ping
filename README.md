# pingtool - monitor many hosts with ICMP echo

pingtool pings up to 2000 hosts at a 1 s interval and shows the state of each host.
It has a GUI (`pingtool`) and a command without a GUI (`pingtool-cli`).
The two programs use the same engine.
pingtool targets Linux (x86_64 and aarch64), Windows (x86_64) and macOS (Apple silicon and Intel).

![pingtool in the dark theme: two DOWN hosts at the top with a red background, one UNRESOLVED host, 19 UP hosts, and one PAUSED host](docs/screenshots/main.png)

## Usage

    pingtool [--hosts FILE]
    pingtool-cli run   --hosts FILE [--interval MS] [--timeout MS]
                       [--format table|jsonl] [--duration S]
    pingtool-cli bench --count N [--interval MS] [--duration S]

## Install

### Windows

Unzip `pingtool-VERSION-windows-x86_64.zip` on Windows 10 or later.
Open `pingtool.exe` for the GUI or run `pingtool-cli.exe` from a terminal.
Both use the Windows ICMP Helper API with a standard user account.

For a quick check, run this from PowerShell in the extracted directory:

```powershell
@('127.0.0.1', '::1') | Set-Content -Encoding ascii .\loopback.csv
.\pingtool-cli.exe run --hosts .\loopback.csv --format jsonl --duration 3
```

Both addresses should report a transition to `UP`.

### macOS

The universal ZIP contains `pingtool.app` and `pingtool-cli`. Both run natively
on Apple silicon and Intel using ICMP datagram sockets without `sudo`.
The deployment target is macOS 13. Both architectures were tested on macOS 26.

The app and CLI are signed ad hoc, without a Developer ID or Apple notarization.
Gatekeeper may block the first launch of either program. A checksum verifies
file integrity but does not identify the publisher. Only proceed if you trust
the source and your organization's policy permits it. See
[Apple's instructions for opening downloaded apps](https://support.apple.com/102445).

Download `pingtool-VERSION-macos-universal.zip` and its `.sha256` file from the
same release. In Terminal, go to the download directory and replace `VERSION`
with the version in the filename. Extract the ZIP only if verification succeeds.

    shasum -a 256 -c pingtool-VERSION-macos-universal.zip.sha256 &&
        ditto -x -k pingtool-VERSION-macos-universal.zip .

In Finder, move `pingtool.app` from the extracted folder to `~/Applications`
(create the folder if needed) and open it there. Launching from a temporary
directory can prevent macOS from identifying the app for local network access,
even if the CLI works. If macOS asks for access, allow it to monitor devices
on your LAN.

To test the CLI, run these commands from the download directory.

    cd pingtool-VERSION-macos-universal
    printf '127.0.0.1,ipv4\n::1,ipv6\n' > loopback.csv
    ./pingtool-cli run --hosts loopback.csv --format jsonl --duration 3

Both addresses should report `UP`. If loopback works but your LAN hosts do
not, check **System Settings > Privacy & Security > Local Network**.

### Linux

Download `pingtool-VERSION-linux-ARCH.tar.gz` of your architecture from the releases page.
Unpack the archive and run the install script:

    tar -xzf pingtool-VERSION-linux-ARCH.tar.gz
    cd pingtool-VERSION-linux-ARCH
    ./install.sh

The script copies the files to `~/.local` and needs no root:

- `~/.local/bin/pingtool` and `~/.local/bin/pingtool-cli`
- `~/.local/share/applications/pingtool.desktop`, for the application menu
- `~/.local/share/icons/hicolor/256x256/apps/pingtool.png`
- `~/.local/share/icons/hicolor/scalable/apps/pingtool.svg`

To install for all users in `/usr/local`, run `sudo ./install.sh --system`.

Some systems do not have `~/.local/bin` in the `PATH`.
To find out, type `command -v pingtool-cli`. If the command prints nothing, add the directory:

    echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc

Then open a new terminal.
Until then, type the full path, for example `~/.local/bin/pingtool-cli`.

The GUI needs glibc 2.28 or later and a working OpenGL driver.
`pingtool-cli` is a static binary and runs on each Linux system of its architecture.

## Permission on Linux

pingtool needs the permission to open an ICMP socket.
Most current Linux distributions give this permission to all users.
If pingtool cannot open an ICMP socket, the GUI shows a dialog, and `pingtool-cli` stops with exit status 2.
Then do one of these steps, and start pingtool again.

Permit ping sockets for all groups (the `ping` command uses the same setting):

    echo 'net.ipv4.ping_group_range = 0 2147483647' | sudo tee /etc/sysctl.d/60-ping-group.conf
    sudo sysctl --system

Or give the binary the raw socket capability:

    sudo setcap cap_net_raw+ep ~/.local/bin/pingtool

NOTE: A capability on a file is lost when you copy or update the file.

The status bar shows the socket type: "ICMP datagram socket" for the first way, "ICMP raw socket" for the second.

## Description

### GUI

Start the GUI from the application menu, or with `pingtool`.
The GUI keeps its host list in `hosts.csv` (see "Files").
With `pingtool --hosts FILE`, the GUI uses the hosts of `FILE` and does not change `hosts.csv`.

The window has these parts, from the top:

1. The menu: File, View, Hosts, Help.
2. The alert area. It shows "Engine not updating" when the data is old, problems with the files, and the bar "Removed n hosts" with Undo.
3. The add field. Type a target and press Enter, or click **Add hosts...** for many targets. **Remove DOWN hosts (n)**, **Pause all**, **Resume all**, and **Settings...** are at the right end of this row.
4. The summary bar: the number of hosts in each state. Click a state to show only the hosts in that state. Click it again to show all hosts.
5. The filter field: text that the target, the label, the IP, or the reverse name must contain. The × in the field clears it. **Freeze order** keeps the order of the rows until you click it again. The counts of shown and selected hosts are at the right.
6. The host table, with the detail panel at the right. The detail panel shows only when a host is selected. **Pin** in the panel, or **View > Keep the detail panel open**, keeps it open. **Close** clears the selection.
7. The event panel: the newest state changes first. It starts collapsed. Click its title to open it. Its title shows the count and the last change to `DOWN`, `UNRESOLVED`, or `STALE`, also when the panel is collapsed. Filter by the selected hosts or by the new state. **Copy** copies the shown events as tab-separated text.
8. The status bar: socket type, number of hosts, probes for each second, data age, and diagnostic counters.

Select **View > Theme** for the light theme, the dark theme, or the theme of the system.
Select **View > Density** for the row height: compact, normal, or comfortable.

![pingtool in the light theme with compact rows](docs/screenshots/light.png)

To work with hosts:

- Click a row to select it. Ctrl-click adds a row. Shift-click selects a range.
- Right-click a row for Pause, Resume, Reset counters, Edit settings, Copy target, Copy IP, and Remove. The menu opens at once and does not change the selection. On a selected row it acts on all selected hosts. On another row it acts on that host only. The first line of the menu names the hosts.
- **Remove DOWN hosts (n)** in the top bar and in the Hosts menu removes every `DOWN` host, also hosts that are not selected. Undo is available for 10 s.
- Click a column header to sort. Click it again to change the direction. When sorting by RTT, hosts without a measurement stay at the end in both directions. Equal values keep host ID order.
- A `DOWN` row has a red background, and its loss is red. A `DEGRADED` row shows the value at or above its threshold in amber. A row that changes its state is highlighted for 2 s.
- Right-click a column header, or select **View > Columns**, to show, hide, or move columns.

Keys (when no text field has the focus):

| Key | Action |
|---|---|
| Ctrl+F | Put the focus on the filter |
| Ctrl+A | Select all hosts that the filter shows |
| Up, Down, Page Up, Page Down, Home, End | Select another row. With Shift, extend the selection |
| Space | Pause the selected hosts. If all of them have the state `PAUSED`, resume them |
| Delete | Remove the selected hosts (Undo is available for 10 s) |
| Enter | Edit the settings of the selected hosts |
| Ctrl+plus, Ctrl+minus, Ctrl+0 | Change the zoom |

The detail panel shows all values of the first selected host, a plot of the last 600 results, and its last 10 state changes. Its buttons Pause or Resume, Reset counters, Copy IP, and Remove act on that host only.
A lost probe is a square at the top of the plot.

![The detail panel of the selected host fw-edge01, with its buttons and all its values](docs/screenshots/detail.png)

### States

Each state has a label, a shape, and a color.
The label and the shape are always visible, so the table is correct also without color.

| State | Shape | Meaning |
|---|---|---|
| `DOWN` | Filled square | The host did not reply to 3 consecutive probes (`state.down_after`). |
| `DEGRADED` | Filled triangle | The host replies, but 5 % or more of the last 100 probes got no reply. Or the average RTT of the last 10 probes is at or above `state.rtt_warn_ms`. |
| `UP` | Filled circle | The host replies. |
| `UNRESOLVED` | Square with "?" | pingtool has no address for the target. It sends no probes. |
| `PENDING` | Circle outline | No probe has a result yet. |
| `PAUSED` | Two bars | The user paused the host. |
| `STALE` | Clock | pingtool has no new result. This shows a fault in pingtool, not in the host. |

A `DOWN` host leaves `DOWN` after 1 reply (`state.up_after`).
The reason column gives the cause of `DOWN` and `UNRESOLVED`, for example "no reply", "Destination Host Unreachable from 192.0.2.1", or "Name or service not known".
pingtool shows a missing value as `-`, never as 0.

### pingtool-cli

`pingtool-cli run` pings the hosts of a host list until interrupted with Ctrl+C or stopped by `--duration`.
On Linux and macOS it also stops on SIGTERM.
With `--format table`, it prints a summary line and one line for each host at each second.
With `--format jsonl`, it prints one JSON object for each state change.

`pingtool-cli bench` pings `N` addresses in `127.0.0.0/8`, from `127.0.0.1` up.
On macOS it uses `N` independent entries for `127.0.0.1` because the other addresses may not be assigned.
It prints how exact the send times were, the replies for each second, the CPU time, and the peak memory.
The send time percentiles and maximum are bounds from a histogram with 0.1 ms steps.
The last bucket covers all deviations of 6.3 ms or more, shown as `>= 6.3 ms`.

`pingtool-cli` prints the table, the JSON lines, and the bench results to stdout.
It prints the socket type, the lines of the host list with an error, and the errors to stderr.

Both programs write diagnostic messages to stderr, with times in UTC.
The events file and the JSON lines use the local time.

## Options

`--hosts FILE`
: The host list. See "Host list".

`--interval MS` (pingtool-cli)
: The time between two probes of a host in milliseconds, from 100 to 3600000.
  The default is 1000.
  For `run`, a value in the host list has priority.

`--timeout MS` (pingtool-cli run)
: The time after which a probe without a reply is lost, in milliseconds, from 50 to 30000.
  The default is 1000.
  A value in the host list has priority.

`--format table|jsonl` (pingtool-cli run)
: The output. The default is `table`.

`--duration S` (pingtool-cli)
: Stop after `S` seconds.
  `run` has no default and runs until a signal.
  The default for `bench` is 10.

`--count N` (pingtool-cli bench)
: The number of addresses, from 1 to 1000000. This option is necessary for `bench`.

## Configuration

The GUI keeps its settings in `settings.toml`.
Select **File > Settings...** to change them.
The dialog has five sections: Probe defaults, State detection, DNS resolution, Appearance, and Advanced.
Point to a label to see what the value does.
With **View > Debug** on, the description also names the key in `settings.toml`.
**Restore defaults** sets the values of the dialog to the defaults. The columns and their widths stay.
**Apply and save** is available only after a change.
A key that is missing in the file has its default value.

| Key | Default | Meaning |
|---|---|---|
| `defaults.interval_ms` | 1000 | Interval of new hosts, 100 to 3600000 |
| `defaults.timeout_ms` | 1000 | Timeout of new hosts, 50 to 30000 |
| `defaults.payload_len` | 32 | Payload size of new hosts in bytes, 0 to 65000 |
| `defaults.ttl` | 64 | TTL of new hosts, 1 to 255 |
| `defaults.dont_fragment` | false | DF flag of new hosts (IPv4) |
| `defaults.family` | `"any"` | Address family of new hosts: `"any"` (IPv4 first), `"v4"`, or `"v6"` |
| `state.down_after` | 3 | Consecutive lost probes until `DOWN`, 1 to 1000 |
| `state.up_after` | 1 | Consecutive replies until a host leaves `DOWN`, 1 to 1000 |
| `state.loss_warn_pct` | 5.0 | Loss in percent for `DEGRADED`, 0 to 100 |
| `state.rtt_warn_ms` | 0.0 | Average 10 RTT in milliseconds for `DEGRADED`. 0 turns the check off |
| `state.loss_window` | 100 | Number of probes of the loss value, 1 to 600 |
| `resolve.mode` | `"once"` | `"once"`: look up a name one time. `"continuous"`: look it up again after `refresh_s` |
| `resolve.refresh_s` | 300 | Time until the next lookup in the mode `continuous`, in seconds |
| `resolve.retry_s` | 30 | Time until the next lookup after a failed lookup, in seconds |
| `resolve.reverse` | true | Look up the names of the addresses for the column "Name" |
| `resolve.unresolved_counts_as_lost` | false | Count a failed lookup as a lost probe at each interval |
| `ui.update_rate` | auto | Table updates and redraws each second: `auto`, `1`, `2`, or `4`. `auto` is 1 in a farglass session, else 4 |
| `ui.columns` | see below | Visible columns, in their order |
| `ui.column_widths` | empty | Column widths in points that you set, by column key. "Fit column" in the header menu removes a width |
| `ui.zoom` | 1.0 | Zoom of the window, 0.5 to 3.0 |
| `ui.theme` | `"system"` | `"system"`, `"light"`, or `"dark"`. View > Theme also sets it |
| `ui.spark_scale_ms` | 0 | Top of the "Last 30" RTT scale in milliseconds, the same for all hosts, 0 to 60000. 0 gives each host its own scale |
| `ui.density` | `"normal"` | Row height of the table: `"compact"` 20, `"normal"` 23, `"comfortable"` 27 points |
| `log.csv` | true | Write the state changes to the events files |

The column keys are:

    state, target, target_ip, label, ip, name, rtt, avg10, min, max, avg, jitter, loss,
    sent, received, lost, late, spark, state_since, reason, interval, timeout,
    size, ttl, df, reply_ttl

The default is `["state", "target", "ip", "rtt", "avg10", "loss", "sent", "received", "lost", "spark", "state_since", "reason"]`.
The State column is always visible. `target_ip` is the column "Target / IP": it shows an IP target once, and for a name it shows the address in the tooltip.

In the mode `continuous`, a name can get a new address.
pingtool then writes the event "Address changed from A to B", keeps the counters, and pings the new address.
If a lookup fails for a host that has an address, the host keeps the address.

## Exit status

`pingtool-cli`:

| Status | Meaning |
|---|---|
| 0 | Normal stop. |
| 1 | Usage error, or the host list has no valid target. |
| 2 | The ICMP backend could not start. On Linux, see "Permission on Linux". |

## Files

| File | Linux path | Windows path | Content |
|---|---|---|---|
| `settings.toml` | `$XDG_CONFIG_HOME/pingtool/` (default `~/.config/pingtool/`) | `%APPDATA%\pingtool\config\` | The settings of the GUI |
| `hosts.csv` | `$XDG_DATA_HOME/pingtool/` (default `~/.local/share/pingtool/`) | `%APPDATA%\pingtool\data\` | The host list of the GUI |
| `events-YYYY-MM-DD.csv` | `$XDG_DATA_HOME/pingtool/` | `%APPDATA%\pingtool\data\` | The state changes of one local day |

On macOS the GUI stores all three files in `~/Library/Application Support/pingtool/`.

The GUI writes `hosts.csv` 2 s after the last change of the host list, and at the exit.
It writes a temporary file first and then renames it, so the old file stays complete until the new file is complete.

If `settings.toml` is not valid, the GUI shows the error, uses the defaults, and does not change the file.
If you then apply new settings, the GUI first copies the old file to `settings.toml.bak`.
If lines of `hosts.csv` are not valid, the GUI shows the errors and copies the file to `hosts.csv.bak` before the next write.

An events file has the header `time,id,target,from,to,reason` and one line for each state change.
With `log.csv` enabled, the GUI starts logging before it adds the initial hosts.
This includes the first transition to `UP` even when a host replies immediately.
The time is in local time with the UTC offset, for example `2026-11-26T14:03:11.204+01:00`.
A new file starts at local midnight.

## Host list

A host list has one target for each line:

    # Lines that start with # are comments. Empty lines are ignored.
    # target[,label[,interval_ms[,timeout_ms[,payload_len[,ttl[,df[,family[,paused]]]]]]]]
    fw01.cyberdyne.example,core firewall
    192.0.2.0/28
    192.0.2.100-192.0.2.120,,500,800
    198.51.100.7-12
    2001:db8::1,,,,64,,0

An empty field uses the default.
A header line `target,label,...` is optional.
`family` is `any`, `v4`, or `v6`.
`df` and `paused` are `0` or `1`.
A label with a comma must be in double quotes.

A target is one of these:

- An IPv4 or IPv6 address.
- A hostname.
- An IPv4 range: `192.0.2.10-192.0.2.20` or `192.0.2.10-20`.
- A CIDR prefix. For an IPv4 prefix of `/30` or shorter, pingtool does not ping the network address and the broadcast address.

One line can give 65536 targets at most.
An IPv6 prefix must be `/112` or longer.
pingtool reports each line with an error and its line number, and uses the other lines.

Select **File > Import hosts...** to add the hosts of a file.
The import also reads the target list of the old Windows tool "Ping Tool" (title "* Ping Tool Targetlist of ..."). From such a file it takes the IPv4 address of each line and ignores the list numbers and the names in parentheses. UTF-16 and Windows code page files work.
The file picker of pingtool opens. Double-click a folder to open it, and a file to import it. Up, Down, Enter, and Backspace also work.
**System dialog...** in the picker opens the file dialog of your desktop instead, for example for bookmarks and network folders.
The import skips each host that exists with the same settings.
Select **File > Export all n hosts...** or **Export n selected hosts...** to write a host list with all fields.

## Examples

Ping the loopback address and print each state change:

    $ printf '127.0.0.1,loopback\n' > hosts.csv
    $ pingtool-cli run --hosts hosts.csv --format jsonl --duration 3
    ICMP datagram socket
    {"time":"2026-11-26T14:03:11.204+01:00","id":1,"target":"127.0.0.1","from":"PENDING","to":"UP","reason":null}

The line "ICMP datagram socket" comes from stderr, the JSON line from stdout.

Print a table at each second, with a host that does not reply (192.0.2.1 is an address for documentation):

    $ printf '127.0.0.1\n192.0.2.1\n' > hosts.csv
    $ pingtool-cli run --hosts hosts.csv --interval 500 --duration 4

The last table looks like this (shortened):

    STATE      TARGET     IP          RTT (ms) AVG10 (ms) LOSS (%)  SENT  RECV  LOST  REASON
    UP         127.0.0.1  127.0.0.1       0.05       0.05      0.0     8     8     0  -
    DOWN       192.0.2.1  192.0.2.1          -          -    100.0     8     0     6  no reply

Start the GUI with a host list for this session only:

    $ pingtool --hosts hosts.csv

Measure the engine with 2000 loopback entries for 20 s:

    $ pingtool-cli bench --count 2000 --duration 20

## Caveats

- pingtool does not support IPv6 link-local addresses (`fe80::/10`), because they need an interface. It reports them as an error.
- Linux sends about 1 ICMP error for each second to one host. With many unreachable hosts behind one router, some probes get no error. These probes show "no reply" instead of the ICMP text. The state is `DOWN` in both cases.
- After a "Frag needed and DF set" error, Linux knows the smaller path MTU. The next probes with DF then fail locally with "Frag needed and DF set (local)".
- macOS limits ICMPv6 traffic. At high rates, even `::1` can lose replies because requests and replies both count toward the limit.
- On Linux and macOS, pingtool uses the kernel receive timestamp for RTT when available. A step of the system clock can affect RTT. pingtool drops an RTT below 0 or above 60 s.
- On Windows, the ICMP Helper API reports RTT in whole milliseconds. An RTT reported as zero appears as `<1` in the host table. IPv6 reply hop limit is unavailable, and ICMP error details depend on the status returned by Windows.

## Build

Install Rust 1.95 or later, then:

    cargo build --release

The binaries are in `target/release/` (`pingtool` and `pingtool-cli`, with `.exe` extensions on Windows).
On Windows, use the x64 MSVC Rust toolchain and the MSVC build tools.
On macOS, install the Xcode Command Line Tools. The GUI uses Metal by default.
See [building and testing the universal ZIP](docs/macos.md).

To test:

    cargo test --workspace

To check the Linux release GUI with 2,000 loopback hosts, install Python 3, Xvfb,
xauth, Mesa and the X11 libraries (including `libxkbcommon-x11-0` on Debian
and Ubuntu). Run the following commands as a regular user with
[ping socket access](#permission-on-linux).

    cargo build --release --locked -p pingtool-gui
    python3 tests/gui/monitor.py target/release/pingtool target/gui-check

The test uses temporary settings and sorts the table by RTT. It runs each theme
for 20 seconds, checks that the event log shows all 2,000 hosts as `UP` and checks
the seven summary symbols in grayscale. Each UI frame must take less than 8 ms,
including the first table layout. The measurement excludes GPU work.
The output directory contains `light.ppm`, `dark.ppm` and a timing log for each theme.
During timed GUI runs (`--quit-after`), the log reports every draw that takes
at least 8 ms, or the slowest draw if all pass. `frame` counts calls to
`App::draw` from 1. The exit log uses the same counter for `frames`,
including the final draw and any extra layout passes.
`wall_ms` is elapsed time and `thread_cpu_ms` is the CPU
time of the GUI thread alone, or `unavailable` if the clock cannot be read.
The clocks can differ in resolution. A large gap can indicate waiting or
preemption. Only elapsed time determines whether the test passes.

On Linux, build the debug CLI and run the network namespace tests:

    cargo build --locked -p pingtool-cli
    PINGTOOL_NETNS_STRICT=1 tests/netns/run-all.sh target/debug/pingtool-cli

The tests in `tests/netns/` need no root.
They need user namespaces (`unshare -rn`).
Strict mode fails the run if any test is skipped, as in CI.
The loss test also needs `tc` and the kernel module `sch_netem`.

To test a Linux release, put the archive and its `.sha256` file in the same directory.
Run this command on a Linux host with Docker, using the file name of your package:

    sh tests/linux/run.sh dist/pingtool-VERSION-linux-x86_64.tar.gz

CI runs the same test for x86_64 and aarch64. It installs the package as an ordinary
user on Debian 12, Ubuntu 22.04 and Fedora 45. It checks the desktop entry and icons,
then verifies that the installed CLI and GUI both report `127.0.0.1` and `::1` as UP.
The GUI runs under Xvfb with Mesa software rendering. No host display is needed.

To make the screenshots in `docs/screenshots/` again:

    cargo build -p pingtool-gui
    scripts/screenshots.sh

The script needs a display, ping sockets, and Pillow (`python3-pil`).
The GUI writes each image itself, so the colors are those of the renderer.

## See also

ping(8), `docs/spec.md` (the specification)
