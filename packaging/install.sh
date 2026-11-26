#!/bin/sh
# install.sh - install pingtool for the current user or for all users.
#
# Usage: ./install.sh [--system]
#
# Without --system, the files go to ~/.local (no root necessary).
# With --system, the files go to /usr/local (run with sudo).
#
# Exit status:
#   0  The files are installed.
#   1  A copy failed.
#   2  Usage error.

set -eu

case "${1:-}" in
    "") prefix="$HOME/.local" ;;
    --system) prefix=/usr/local ;;
    *) echo "Usage: ./install.sh [--system]" >&2; exit 2 ;;
esac

here=$(dirname "$0")
install -D -m 755 "$here/pingtool" "$prefix/bin/pingtool"
install -D -m 755 "$here/pingtool-cli" "$prefix/bin/pingtool-cli"
install -D -m 644 "$here/pingtool.png" "$prefix/share/icons/hicolor/256x256/apps/pingtool.png"
install -D -m 644 "$here/pingtool.svg" "$prefix/share/icons/hicolor/scalable/apps/pingtool.svg"
sed "s|^Exec=pingtool$|Exec=$prefix/bin/pingtool|" "$here/pingtool.desktop" > "$here/.pingtool.desktop"
install -D -m 644 "$here/.pingtool.desktop" "$prefix/share/applications/pingtool.desktop"
rm -f "$here/.pingtool.desktop"

echo "Installed pingtool in $prefix."
group_range=$(cat /proc/sys/net/ipv4/ping_group_range 2>/dev/null || echo "")
if [ "$group_range" = "1	0" ] || [ -z "$group_range" ]; then
    echo "This machine does not permit ping sockets. See the README, section Permission."
fi
