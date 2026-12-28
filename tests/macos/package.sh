#!/bin/bash
# Test the files users receive, using the native slice selected by macOS.
# Usage: bash tests/macos/package.sh DIST_DIR
set -euo pipefail
[[ $(uname -s) == Darwin && $(id -u) != 0 && $# == 1 ]]
tests=$(cd "$(dirname "$0")" && pwd)
dist=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$dist"
archives=(pingtool-*-macos-universal.zip)
[[ ${#archives[@]} == 1 && -f ${archives[0]} ]]
archive=${archives[0]}
shasum -a 256 -c "$archive.sha256"
shasum -a 256 "$archive"
ditto -x -k "$archive" "$work"
cd "$work/${archive%.zip}"
app=pingtool.app
gui="$app/Contents/MacOS/pingtool"
cli=./pingtool-cli
for exe in "$gui" "$cli"; do
    test -x "$exe"
    lipo "$exe" -verify_arch arm64 x86_64
done
codesign --verify --strict --all-architectures "$app"
codesign --verify --strict --all-architectures "$cli"
test -s "$app/Contents/Resources/pingtool.icns"
plutil -lint "$app/Contents/Info.plist"
# Keep the GUI settings and event log separate from the user's files.
export HOME="$work/home"
mkdir "$HOME"
printf '127.0.0.1,ipv4\n::1,ipv6\n' > loopback.csv
"$cli" run --hosts loopback.csv --format jsonl --duration 2 | tee loopback.jsonl
for address in 127.0.0.1 ::1; do
    grep -Fq "\"target\":\"$address\",\"from\":\"PENDING\",\"to\":\"UP\"" loopback.jsonl
done
awk 'BEGIN { for (i = 1; i <= 2000; i++) print "127.0.0.1,loop-" i }' > many.csv
"$cli" run --hosts many.csv --duration 3 --format jsonl --diagnostics > /dev/null 2>stats
cat stats
grep -q 'hosts=2000 up=2000 .*send_errors=0 ' stats
for run in 1 2 3; do
    "$cli" bench --count 2000 --duration 12 | tee bench
    awk '/^up 2000 of 2000, all up after / && $8 <= 3 { ok=1 } END { exit !ok }' bench
done
bash "$tests/timeout.sh" "$cli"
"$gui" --hosts many.csv --sort rtt --quit-after 6 --screenshot "$work/table.ppm" 2>&1 | tee gui.log
grep -q 'pingtool stops' gui.log
test -s "$work/table.ppm"
test "$(head -n 1 "$work/table.ppm")" = P6
# The first transition can occur before the first frame. Check each ID,
# including one that would already have left the 1000-event UI history.
awk -F, '$3 == "127.0.0.1" && $4 == "PENDING" && $5 == "UP" { up[$2]++ }
         END { for (i=1; i<=2000; i++) if (up[i] != 1) exit 1 }' \
    "$HOME/Library/Application Support/pingtool"/events-*.csv
