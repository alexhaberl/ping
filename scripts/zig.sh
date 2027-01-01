#!/usr/bin/env bash
# Fetch once per workflow, then verify and install in each Linux cross build.
set -euo pipefail

# Update together from https://ziglang.org/download/index.json (x86_64-linux).
version=0.17.1
sha256=3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a
key=RWSGOq2NVecA2UPNdBUZykf1CCb147pkmdtYxgb3Ti+JO/wCYvhbAb/U
file=zig-x86_64-linux-$version.tar.xz
archive=${RUNNER_TEMP:?}/zig.tar.xz

verify_hash() {
    printf '%s  %s\n' "$sha256" "$1" | sha256sum --check
}

download() {
    curl --fail --silent --show-error --location --proto '=https' \
        --connect-timeout 5 --max-time "$1" --speed-limit 1024 --speed-time 10 \
        --output "$2" "$3?source=github-pingtool"
}

fetch() {
    if [[ -f $archive ]] && verify_hash "$archive"; then
        echo "Using cached Zig $version"
        return
    fi

    if ! command -v minisign >/dev/null; then
        sudo apt-get -o Acquire::Retries=2 update -qq
        sudo apt-get -o Acquire::Retries=2 install -y --no-install-recommends minisign
    fi

    # A short list from https://ziglang.org/download/community-mirrors.txt
    # keeps the build independent of the availability of the index and mirror list.
    mapfile -t mirrors < <(shuf -e https://pkg.hexops.org/zig https://zigmirror.hryx.net/zig \
        https://ziglang.freetls.fastly.net)
    local base tmp comment
    tmp=$(mktemp -d "$RUNNER_TEMP/zig-download.XXXXXX")
    for base in "${mirrors[@]}" "https://ziglang.org/download/$version"; do
        echo "Trying $base/$file"
        if download 10 "$tmp/$file.minisig" "$base/$file.minisig" &&
            download 40 "$tmp/$file" "$base/$file" &&
            verify_hash "$tmp/$file" &&
            comment=$(minisign -QVm "$tmp/$file" -P "$key") &&
            [[ $comment == *$'\t'"file:$file"$'\t'* ]]; then
            mv "$tmp/$file" "$archive"
            return
        fi
        echo "Failed to fetch or verify Zig from $base" >&2
    done
    echo "No verified download of $file was available" >&2
    exit 1
}

case "${1:-}" in
    fetch) fetch ;;
    install)
        verify_hash "$archive"
        dir=$(mktemp -d "$RUNNER_TEMP/zig.XXXXXX")
        tar -xJf "$archive" -C "$dir" --strip-components=1
        actual=$("$dir/zig" version)
        echo "Zig $actual"
        [[ $actual == "$version" ]]
        echo "$dir" >> "${GITHUB_PATH:?}"
        ;;
    *) echo "Usage: $0 fetch|install" >&2; exit 2 ;;
esac
