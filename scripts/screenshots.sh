#!/bin/sh
# screenshots.sh - take the screenshots of the README with the GUI.
#
# Usage: scripts/screenshots.sh
#
# The script runs target/release/pingtool (or target/debug/pingtool) three times with a
# demo host list and a temporary configuration. The GUI writes each screenshot itself
# (hidden option --screenshot), so that the colors are those of the renderer. Pillow
# converts the images to PNG in docs/screenshots/.
#
# The demo hosts are loopback addresses (UP), TEST-NET addresses (DOWN), and a name
# that does not resolve (UNRESOLVED). The machine needs a display and ping sockets.
#
# Exit status:
#   0  The screenshots are written.
#   1  The binary, the display, or Pillow is missing, or a run failed.

set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
bin="$root/target/release/pingtool"
[ -x "$bin" ] || bin="$root/target/debug/pingtool"
[ -x "$bin" ] || { echo "Build pingtool first: cargo build -p pingtool-gui" >&2; exit 1; }
python3 -I -c "import PIL" 2>/dev/null || { echo "screenshots.sh needs Pillow (python3-pil)." >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
out="$root/docs/screenshots"
mkdir -p "$out" "$work/config/pingtool" "$work/data"

cat > "$work/hosts.csv" <<'HOSTS'
target,label,interval_ms,timeout_ms,payload_len,ttl,df,family,paused
127.0.0.1,core-sw01
127.0.0.2,core-sw02
127.0.0.3,dist-sw-a
127.0.0.4,dist-sw-b
127.0.0.5,fw-edge01
127.0.0.6,fw-edge02
127.0.0.7,vpn-gw01
127.0.0.8,wlc01
127.0.0.9,access-sw-1a
127.0.0.10,access-sw-1b
127.0.0.11,access-sw-2a
127.0.0.12,access-sw-2b
127.0.0.13,access-sw-3a
127.0.0.14,dns01
127.0.0.15,dns02
127.0.0.16,ntp01
127.0.0.17,syslog01
127.0.0.18,backup01,,,,,,,true
::1,mgmt-v6
localhost,jump-host
192.0.2.10,branch-gw-linz
192.0.2.11,ap-lobby
printer-3og.invalid,printer-3og
HOSTS

# $1 name, $2 theme, $3 density, $4 extra options
shot() {
    cat > "$work/config/pingtool/settings.toml" <<SETTINGS
[ui]
theme = "$2"
density = "$3"
columns = ["state", "target_ip", "label", "rtt", "avg10", "loss", "sent", "received", "lost", "spark", "state_since", "reason"]
SETTINGS
    # shellcheck disable=SC2086
    XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" \
        "$bin" --hosts "$work/hosts.csv" --quit-after 16 --screenshot "$work/$1.ppm" $4 2>/dev/null
    python3 -I -c 'import sys; from PIL import Image; Image.open(sys.argv[1]).save(sys.argv[2], optimize=True)' \
        "$work/$1.ppm" "$out/$1.png"
    echo "$out/$1.png"
}

shot main dark normal ""
shot detail dark normal "--select 127.0.0.5"
shot light light compact ""
