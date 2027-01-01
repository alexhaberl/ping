#!/bin/bash
# package-macos.sh VERSION ARM64_BIN_DIR X86_64_BIN_DIR DIST_DIR
set -euo pipefail
[[ $# == 4 && $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][A-Za-z0-9.-]+)?$ ]] || {
    echo 'Usage: package-macos.sh VERSION ARM64_BIN_DIR X86_64_BIN_DIR DIST_DIR' >&2
    exit 2
}
root=$(cd "$(dirname "$0")/.." && pwd)
version=$1
name="pingtool-$version-macos-universal"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
base="$work/$name"
app="$base/pingtool.app"
icon="$work/pingtool.iconset"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$icon" "$4"
cp "$root/README.md" "$root/CHANGELOG.md" "$base/"
plist="$app/Contents/Info.plist"
cp "$root/packaging/Info.plist" "$plist"
for key in CFBundleVersion CFBundleShortVersionString; do
    plutil -replace "$key" -string "${version%%[-+]*}" "$plist"
done
plutil -lint "$plist"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        suffix=''
        if [[ $scale == 2 ]]; then suffix='@2x'; fi
        n=$((size * scale))
        sips -z "$n" "$n" "$root/packaging/pingtool.png" \
            --out "$icon/icon_${size}x${size}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$icon" -o "$app/Contents/Resources/pingtool.icns"

# Actions artifacts do not preserve executable bits. Sign only after lipo.
gui="$app/Contents/MacOS/pingtool"
cli="$base/pingtool-cli"
lipo -create "$2/pingtool" "$3/pingtool" -output "$gui"
lipo -create "$2/pingtool-cli" "$3/pingtool-cli" -output "$cli"
for exe in "$gui" "$cli"; do
    chmod 755 "$exe"
    lipo "$exe" -verify_arch arm64 x86_64
done
for item in "$cli" "$app"; do
    codesign --force --sign - --timestamp=none "$item"
    codesign --verify --strict --all-architectures "$item"
done
ditto -c -k --keepParent "$base" "$4/$name.zip"
(cd "$4" && shasum -a 256 "$name.zip" > "$name.zip.sha256")
