#!/bin/sh
# Usage: sh tests/linux/run.sh path/to/pingtool-VERSION-linux-ARCH.tar.gz
set -eu

file=$(realpath "${1:?missing Linux tar.gz}")
archive=$(basename "$file")
case "$archive" in
    *-linux-x86_64.tar.gz) platform=linux/amd64 ;;
    *-linux-aarch64.tar.gz) platform=linux/arm64 ;;
    *) echo "Unexpected Linux package name: $archive" >&2; exit 2 ;;
esac

for base in debian:12 ubuntu:22.04 fedora:45; do
    echo "=== $base, $archive"
    image=$(docker build -q --platform "$platform" --build-arg BASE="$base" "$(dirname "$0")")
    docker run --rm --platform "$platform" --network none \
        --cap-drop ALL --security-opt no-new-privileges \
        --sysctl 'net.ipv4.ping_group_range=1000 1000' \
        --mount "type=bind,src=$file,dst=/packages/$archive,readonly" \
        --mount "type=bind,src=$file.sha256,dst=/packages/$archive.sha256,readonly" \
        "$image" "$archive"
done
