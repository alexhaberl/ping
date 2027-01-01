# macOS build and test guide

The GUI and CLI use the same Rust engine as Linux and Windows. Each executable
in the archive contains both arm64 and x86_64 code. The build targets macOS
13. The native CI jobs use macOS 26 on Apple silicon and Intel.
The deployment target does not imply testing on every version.

## Native results

[CI on fd177b0](https://github.com/alexhaberl/ping/actions/runs/52311677202)
tested one universal ZIP on two macOS 26.7.3 runners. Both verified the same
SHA-256, both executable architectures and the ad hoc signatures. The packaged
GUI rendered the RTT-sorted table and wrote all 2000 initial UP events to CSV.
The CLI reported both `127.0.0.1` and `::1` UP.

| Native check | Apple silicon | Intel |
|---|---:|---:|
| Workspace tests passed | 293 | 293 |
| Time until all 2000 entries were UP | 1.10-1.12 s | 1.04-1.11 s |
| Median CPU, percent of one core | 8.8% | 17.3% |
| Peak RSS in the reply runs | 9.4 MB | 9.3 MB |
| Entries DOWN with `no reply` after 40 s | 2000 | 2000 |
| Peak active requests during timeouts | 2225 | 2087 |
| Engine shutdown during timeouts | 0.907 ms | 3.406 ms |

The reply measurements cover three 12 s runs per runner with a 1 s interval
and no reported loss. Both exceeded the 5% CPU goal. Some runs also exceeded
the 2 ms target for p99 send deviation. The GUI averaged under 3 ms per frame
on both runners, with two frames over 8 ms on each. These measurements depend
on the runner. [F046](../.project/features/F046-native-macos-gui-and-cli-with-icmp-datag.md)
also records a physical Intel Mac test and the ZIP checksum from CI.

## GUI startup and redraws

The GUI loads the host list before opening the window. The engine sets up
event logging before it adds the hosts and includes them in its first
published snapshot. Each snapshot requests one redraw. Input, dialogs and
highlights can request additional frames. The update rates remain 1, 2 and
4 Hz.

The table lays out only the rows in view. Each row uses the current column
boundaries from the header to position and clip its text. The scroll range
still covers the full filtered list, including when you press Home or End.

On all three platforms, egui rasterizes each glyph at one horizontal pixel
position per size and uses the font outlines without hinting. This reduces
the work needed to draw the first frame. Display scaling and zoom still apply.
Letter edges can look slightly softer on low-resolution screens.

The package check runs the GUI with 2000 labeled entries for `127.0.0.1`,
sorted by RTT. It checks the screenshot and the first UP event for every
host ID. Compare repeated runs of the same workload on the same machine.
`snapshots` gives the last snapshot number seen by the GUI. `frames` counts
calls to `App::draw`, including any extra layout passes.
`mean_ms` covers the last 120 draws, or all draws in a shorter run.
`max_ms` and `over_8ms` include the first draw and the first table layout.
The [frame budget](spec.md#103-performance-targets) measures elapsed time in
`App::draw`. The logged `thread_cpu_ms` helps distinguish time spent on
the GUI thread from time waiting. These figures exclude GPU rendering and
the time to start the process and open the window.

## Build on a Mac

Use a recent Xcode Command Line Tools installation and Rust 1.95 or later.
From the repository root, run the following commands in a regular account.

```sh
export MACOSX_DEPLOYMENT_TARGET=13.0
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo test --locked --workspace
cargo build --locked --release --workspace --target aarch64-apple-darwin
cargo build --locked --release --workspace --target x86_64-apple-darwin
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
bash scripts/package-macos.sh "$version" target/aarch64-apple-darwin/release \
    target/x86_64-apple-darwin/release dist
bash tests/macos/package.sh dist
```

Run the package check in a graphical login session with IP forwarding off.
It includes the [timeout check](#timeout-check) and uses a temporary home
directory for settings and logs. To check the second architecture, copy
the ZIP and its checksum to an otherwise empty `dist/` on the other Mac.
From the same source revision, run `bash tests/macos/package.sh dist` there
and compare the printed SHA-256 values. Running the Intel slice under
translation does not measure native Intel performance.

## Native checks

1. Confirm that the CLI reports both loopback addresses as UP. The native
   tests cover short and long payloads, hop limits and separate instances.
   On Darwin, the 500-entry IPv6 test spreads sends over 2.3 s. Both halves
   of a loopback exchange count towards `net.inet6.icmp6.errppslimit`.
   All 500 must be UP within 3 s, without losses. The IPv4 load test and
   the program defaults keep the 1 s interval.
   Verify the TTL and IPv4 DF bit on a controlled test network. Compare the
   ICMP error reason for a rejected target with a silent timeout.
2. Move the downloaded app to `~/Applications` and open it from Finder
   under a standard account. Check the Dock icon, local network prompt if
   shown, and one permitted LAN host in both interfaces. Follow the
   [download notes](../README.md#macos).
3. Import a host list, pause and resume, sort by RTT, export and reopen it.
   Restart without `--hosts` and check that the host list persists. Compare
   the local timestamps and state transitions with the event CSV in
   `~/Library/Application Support/pingtool/`.
4. The package check exercises the CLI and renders a GUI screenshot with
   2000 rows. Record the frame times in the exit log and the data age in
   the GUI. Measure CPU as a percentage of one core in three 12-second
   loopback runs. Investigate performance deviations and record repeat
   measurements alongside the functional results.

## Timeout check

To run this check separately from the repository root, use
`bash tests/macos/timeout.sh target/release/pingtool-cli` after a native
`cargo build --locked --release -p pingtool-cli`. IP forwarding must be off.
The script checks that `127.0.0.77` is unassigned and routed via `lo0`.
Before and after the load, `127.0.0.1` must answer and `127.0.0.77` must
time out. The fixture leaves the network configuration and firewall alone.

For a separate controlled LAN peer, verify that it replies, arrange for
the peer to silently drop echo requests for the test, then restore replies
and check reachability again. In the extracted directory, set `TARGET` to
the peer's assigned address and run the following commands.

```sh
awk -v ip="$TARGET" 'BEGIN { for (i=1; i<=2000; i++) print ip ",timeout-" i }' > timeout.csv
time ./pingtool-cli run --hosts timeout.csv --interval 1000 --timeout 1000 \
    --duration 40 --format jsonl --diagnostics > timeout.jsonl
```

Expect 2000 DOWN entries with reason `no reply`, zero replies and zero
send errors. The test-only `--diagnostics` switch prints the last snapshot's
counters, peak RSS in bytes, CPU, p99 send deviation and engine shutdown
time to stderr. The numeric `p99_us` value is in microseconds. The `p99_bound`
field tells whether it is an upper bound (`at_most`), a lower bound (`at_least`)
or there were no samples (`none`, with `p99_us=0`).
`peak_active` counts unanswered probes before their deadline.
`peak_retained` counts expired records retained for ten seconds to identify
late replies. Their peaks need not occur at the same instant. Verify that
the process exits without waiting for the late-reply window.
