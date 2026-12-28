#!/bin/bash
# Run only on a fresh GitHub-hosted macOS VM. The temporary packet-filter
# anchor is limited to inbound echo requests on a dedicated loopback address.
# Only the fixture uses sudo. The CLI runs as the original runner user.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
[[ $(uname -s) == Darwin && $(id -u) != 0 && $# == 1 ]]
cli=$1
work=$(mktemp -d)
target=127.0.0.77
anchor=com.apple/pingtool-$$
token=''
alias_added=false
cleanup() {
    if [[ -n $token ]]; then
        sudo -n pfctl -a "$anchor" -F rules
        sudo -n pfctl -X "$token"
    fi
    if $alias_added; then sudo -n ifconfig lo0 -alias "$target"; fi
    rm -rf "$work"
}
trap cleanup EXIT
sudo -n ifconfig lo0 alias "$target" 255.255.255.255
alias_added=true
check_up() {
    printf '%s\n' "$target" > "$work/one.csv"
    "$cli" run --hosts "$work/one.csv" --duration 2 --format jsonl > "$work/check"
    grep -q '"to":"UP"' "$work/check"
}
check_up
token=$(sudo -n pfctl -E 2>&1 | awk '/Token/ { print $NF }')
test -n "$token"
echo "block drop in quick on lo0 inet proto icmp to $target icmp-type echoreq" | sudo -n pfctl -a "$anchor" -f -
awk -v ip="$target" 'BEGIN { for (i = 1; i <= 2000; i++) print ip ",timeout-" i }' > "$work/many.csv"
"$cli" run --hosts "$work/many.csv" --interval 1000 --timeout 1000 --duration 40 \
    --format jsonl --diagnostics > /dev/null 2>"$work/metrics"
cat "$work/metrics"
grep -q 'hosts=2000 up=0 down_no_reply=2000 received=0 .*send_errors=0 ' "$work/metrics"
# A shutdown that drains the full 10 second late-reply window is a regression.
awk -F'shutdown_ms=' 'NF == 2 && $2+0 < 10000 { ok=1 } END { exit !ok }' "$work/metrics"
sudo -n pfctl -a "$anchor" -F rules
check_up
