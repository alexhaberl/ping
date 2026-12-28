#!/bin/bash
# Exercise real timeouts on an unassigned loopback address. No alias, packet
# filter, or privileged command is needed. Fail if the fixture is unsuitable.
set -euo pipefail
[[ $(uname -s) == Darwin && $(id -u) != 0 && $# == 1 ]]
cli=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
target=127.0.0.77
check_fixture() {
    route -n get "$target" | grep -Eq 'interface: lo0$'
    test "$(sysctl -n net.inet.ip.forwarding)" = 0
    local config
    config=$(ifconfig lo0)
    if grep -Fq "inet $target " <<< "$config"; then
        echo "Test address $target is assigned" >&2
        exit 1
    fi
    printf '127.0.0.1,control\n%s,silent\n' "$target" > "$work/check.csv"
    "$cli" run --hosts "$work/check.csv" --interval 1000 --timeout 1000 \
        --duration 5 --format jsonl > "$work/check"
    grep -Fq '"target":"127.0.0.1","from":"PENDING","to":"UP"' "$work/check"
    grep -Fq "\"target\":\"$target\",\"from\":\"DEGRADED\",\"to\":\"DOWN\",\"reason\":\"no reply\"" "$work/check"
}
check_fixture
awk -v ip="$target" 'BEGIN { for (i = 1; i <= 2000; i++) print ip ",timeout-" i }' > "$work/many.csv"
"$cli" run --hosts "$work/many.csv" --interval 1000 --timeout 1000 --duration 40 \
    --format jsonl --diagnostics > /dev/null 2>"$work/metrics"
cat "$work/metrics"
grep -q 'hosts=2000 up=0 down_no_reply=2000 received=0 .*send_errors=0 ' "$work/metrics"
# A shutdown that drains the full 10 second late-reply window is a regression.
awk -F'shutdown_ms=' 'NF == 2 && $2+0 < 10000 { ok=1 } END { exit !ok }' "$work/metrics"
check_fixture
