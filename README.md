# pingtool - monitor many hosts with ICMP echo

pingtool pings up to 2000 hosts at a 1 s interval and shows the state of each host.
It has a GUI (`pingtool`) and a headless command (`pingtool-cli`).
The two programs use the same engine.

NOTE: The GUI is in work. This file describes `pingtool-cli` and the files of the GUI.

## Usage

    pingtool-cli run   --hosts FILE [--interval MS] [--timeout MS]
                       [--format table|jsonl] [--duration S]
    pingtool-cli bench --count N [--interval MS] [--duration S]

## Description

`run` pings the hosts of a host list until it gets SIGINT or SIGTERM.
With `--format table` it prints a summary line and one line for each host at each second.
With `--format jsonl` it prints one JSON object for each state change.

`bench` pings `N` addresses in `127.0.0.0/8`, from `127.0.0.1` up.
It prints how exact the send times were, the replies for each second,
the CPU time of the process, and the peak memory.

pingtool needs the permission to open an ICMP socket.
Most current Linux distributions give this permission to all users.
If `pingtool-cli` stops with exit status 2, do one of these steps.

Permit ping sockets for all groups (the `ping` command uses the same setting):

    echo 'net.ipv4.ping_group_range = 0 2147483647' | sudo tee /etc/sysctl.d/60-ping-group.conf
    sudo sysctl --system

Or give the binary the raw socket capability:

    sudo setcap cap_net_raw+ep /path/to/pingtool-cli

NOTE: A capability on a file is lost when you copy or update the file.

## Options

`--hosts FILE`
: The host list. See "Files".

`--interval MS`
: The time between two probes of a host in milliseconds, from 100 to 3600000.
  The default is 1000.
  For `run`, a value in the host list has priority.

`--timeout MS`
: The time after which a probe without a reply is lost, in milliseconds, from 50 to 30000.
  The default is 1000.
  A value in the host list has priority.

`--format table|jsonl`
: The output of `run`. The default is `table`.

`--duration S`
: Stop after `S` seconds.
  `run` has no default and runs until a signal.
  The default for `bench` is 10.

`--count N`
: The number of addresses for `bench`, from 1 to 1000000.

## States

| State | Meaning |
|---|---|
| `UP` | The host replies. |
| `DEGRADED` | The host replies, but 5 % or more of the last 100 probes are lost. |
| `DOWN` | The host did not reply to three consecutive probes. |
| `UNRESOLVED` | The lookup of the hostname failed. |
| `PENDING` | No probe has a result. |
| `PAUSED` | The user paused the host. |
| `STALE` | The engine has no new result for the host. This shows a fault in pingtool. |

pingtool shows a missing value as `-`, never as 0.

## Exit status

| Status | Meaning |
|---|---|
| 0 | Normal stop. |
| 1 | Usage error, or the host list has no valid target. |
| 2 | No ICMP socket opened. |

## Files

| File | Linux path | Content |
|---|---|---|
| `settings.toml` | `$XDG_CONFIG_HOME/pingtool/` (default `~/.config/pingtool/`) | The settings of the GUI |
| `hosts.csv` | `$XDG_DATA_HOME/pingtool/` (default `~/.local/share/pingtool/`) | The host list of the GUI |

The GUI writes `hosts.csv` 2 s after the last change of the host list, and at the exit.
It writes a temporary file first and then renames it, so the old file stays complete until the new file is complete.
With `pingtool --hosts FILE`, the GUI uses the hosts of `FILE` and does not write `hosts.csv`.

If `settings.toml` is not valid, the GUI shows the error, uses the defaults, and does not change the file.
If lines of `hosts.csv` are not valid, the GUI shows the errors and copies the file to `hosts.csv.bak` before the next write.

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
`family` is `any`, `v4`, or `v6`. `paused` and `df` are `0` or `1`.

A target is one of these:

- An IPv4 or IPv6 address.
- A hostname.
- An IPv4 range: `192.0.2.10-192.0.2.20` or `192.0.2.10-20`.
- A CIDR prefix. For an IPv4 prefix of `/30` or shorter,
  pingtool does not ping the network address and the broadcast address.

One line can give 65536 targets at most.
An IPv6 prefix must be `/112` or longer.
`run` prints each line with an error and its line number to stderr, and uses the other lines.

## Examples

Ping two hosts and print the state changes:

    $ printf '192.0.2.1,gateway\nfw01.cyberdyne.example\n' > hosts.csv
    $ pingtool-cli run --hosts hosts.csv --format jsonl
    ICMP datagram socket
    {"time":"2026-11-26T14:03:11.204+01:00","id":1,"target":"192.0.2.1","from":"PENDING","to":"UP","reason":null}

Measure the engine with 2000 addresses for 20 s:

    $ pingtool-cli bench --count 2000 --duration 20

## Build

    cargo build --release

The binaries are `target/release/pingtool` and `target/release/pingtool-cli`.
`docs/spec.md` is the specification.
