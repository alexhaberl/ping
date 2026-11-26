#!/bin/sh
# package.sh - make the Linux tar.gz of a release.
#
# Usage: scripts/package.sh VERSION ARCH GUI_BINARY CLI_BINARY OUT_DIR
#
# The archive pingtool-VERSION-linux-ARCH.tar.gz has one directory with the GUI binary,
# the static CLI binary, install.sh, the .desktop file, the 256 px icon, the SVG icon,
# and the README.
#
# Exit status:
#   0  The archive is in OUT_DIR.
#   1  A file is missing or the archive failed.
#   2  Usage error.

set -eu

if [ $# -ne 5 ]; then
    echo "Usage: package.sh VERSION ARCH GUI_BINARY CLI_BINARY OUT_DIR" >&2
    exit 2
fi
version=$1
arch=$2
gui=$3
cli=$4
out=$5
root=$(cd "$(dirname "$0")/.." && pwd)
name="pingtool-$version-linux-$arch"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
install -m 755 "$gui" "$work/$name/pingtool"
install -m 755 "$cli" "$work/$name/pingtool-cli"
install -m 755 "$root/packaging/install.sh" "$work/$name/install.sh"
install -m 644 "$root/packaging/pingtool.desktop" "$work/$name/pingtool.desktop"
install -m 644 "$root/packaging/pingtool.png" "$work/$name/pingtool.png"
install -m 644 "$root/packaging/pingtool.svg" "$work/$name/pingtool.svg"
install -m 644 "$root/README.md" "$work/$name/README.md"
[ -f "$root/CHANGELOG.md" ] && install -m 644 "$root/CHANGELOG.md" "$work/$name/CHANGELOG.md"

mkdir -p "$out"
tar -C "$work" --owner=0 --group=0 --numeric-owner -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "$out/$name.tar.gz"
