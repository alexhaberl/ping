# macOS build and test guide

The GUI and CLI use the same Rust engine as Linux and Windows. Each executable
in the archive contains both arm64 and x86_64 code. The build targets macOS
13. The native CI jobs use macOS 26 on Apple silicon and Intel.
The deployment target does not imply testing on every version. See [F046](../.project/features/F046-native-macos-gui-and-cli-with-icmp-datag.md)
for recorded results.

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

Use a directory containing just the ZIP under test and its checksum for
the package check. Run it in a graphical login session. To test both slices,
run the same ZIP on an Intel Mac and an Apple silicon Mac. Compare SHA-256
values. Running the Intel slice under translation does not measure native
Intel performance.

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
   under a standard account. Check the
   Dock icon, local network prompt if shown, and one permitted LAN host in
   both interfaces. Follow the [download notes](../README.md#macos).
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

On a Mac with IP forwarding off, run `bash tests/macos/timeout.sh ./pingtool-cli`.
The script checks that `127.0.0.77` is unassigned and routed via `lo0`.
Before and after the load, `127.0.0.1` must answer and `127.0.0.77` must
time out. The fixture leaves the network configuration and firewall alone.

For a separate controlled LAN peer, verify that it replies, arrange for
the peer to silently drop echo requests for the test, then restore replies
and check reachability again. Use the peer's assigned address in `TARGET`.

```sh
awk -v ip="$TARGET" 'BEGIN { for (i=1; i<=2000; i++) print ip ",timeout-" i }' > timeout.csv
time ./pingtool-cli run --hosts timeout.csv --interval 1000 --timeout 1000 \
    --duration 40 --format jsonl --diagnostics > timeout.jsonl
```

Expect 2000 DOWN entries with reason `no reply`, zero replies and zero
send errors. The test-only `--diagnostics` switch prints the last snapshot's
counters, peak RSS in bytes, CPU, p99 send deviation and engine shutdown
time to stderr. `peak_active` counts unanswered probes before their deadline.
`peak_retained` counts expired records retained for ten seconds to identify
late replies. Their peaks need not occur at the same instant. Verify that
the process exits without waiting for the late-reply window.
