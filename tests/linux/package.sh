#!/bin/sh
# Run inside the test image. The release archive and its checksum are in /packages.
set -eu

archive=$1
test "$(id -u)" != 0
test "${archive##*-}" = "$(uname -m).tar.gz"
(cd /packages && sha256sum -c "$archive.sha256")

HOME=$(mktemp -d)
export HOME XDG_RUNTIME_DIR="$HOME/runtime" XDG_DATA_HOME="$HOME/.local/share"
mkdir -m 700 "$XDG_RUNTIME_DIR"
cd "$HOME"
tar -xzf "/packages/$archive"
dir=${archive%.tar.gz}
test -s "$dir/README.md"
"$dir/install.sh"

bin=$HOME/.local/bin
desktop=$XDG_DATA_HOME/applications/pingtool.desktop
desktop-file-validate "$desktop"
grep -Fx "Exec=$bin/pingtool" "$desktop"
grep -Fx 'Icon=pingtool' "$desktop"
test -s "$XDG_DATA_HOME/icons/hicolor/256x256/apps/pingtool.png"
test -s "$XDG_DATA_HOME/icons/hicolor/scalable/apps/pingtool.svg"

printf '127.0.0.1,ipv4\n::1,ipv6\n' > hosts.csv
timeout 20 "$bin/pingtool-cli" run --hosts hosts.csv --format jsonl --duration 3 > cli.jsonl
cat cli.jsonl
for address in 127.0.0.1 ::1; do
    grep -Fq "\"target\":\"$address\",\"from\":\"PENDING\",\"to\":\"UP\"" cli.jsonl
done

# Releases through 0.2.3 can send the first probe before opening the event log.
# Start with a third loopback address so both tested targets get their own later
# time slots. Use a fresh log directory for the GUI.
{ echo '127.0.0.2,startup'; cat hosts.csv; } > gui.csv
export XDG_DATA_HOME="$HOME/gui-data"
timeout 30 xvfb-run -a -s '-screen 0 1440x900x24' "$bin/pingtool" \
    --hosts gui.csv --quit-after 5 --screenshot "$HOME/window.ppm"
test "$(head -n 1 window.ppm)" = P6
# The smallest supported window is 640 by 400, with three bytes per pixel.
test "$(wc -c < window.ppm)" -gt "$((640 * 400 * 3))"
cat "$XDG_DATA_HOME/pingtool"/events-*.csv > gui-events.csv
cat gui-events.csv
for address in 127.0.0.1 ::1; do
    grep -Fq ",$address,PENDING,UP," gui-events.csv
done
