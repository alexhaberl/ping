#!/bin/sh
# loss_delay.sh - make sure that pingtool measures a known loss and a known delay.
#
# Usage: tests/netns/loss_delay.sh PINGTOOL_CLI
#
# The script makes a user and network namespace with unshare -rn, and a second network
# namespace at the other end of a veth pair. tc netem on veth0 drops 10 % of the echo
# requests and delays the others by 20 ms. Ten hosts ping the other end at an interval of
# 100 ms for 11 s, so each host has a full loss window of 100 probes.
#
# Expected: the mean loss window of the hosts is 10 % plus or minus 3 %, and the mean RTT
# is 20 ms plus or minus 1 ms.
#
# Exit status:
#   0  Loss and RTT are in the limits.
#   1  Loss or RTT is not in the limits.
#   2  Usage error.
#   77 No user namespaces, no tc, or no sch_netem (skip). Load the module with
#      "sudo modprobe sch_netem".

set -eu

if [ $# -ne 1 ]; then
    echo "Usage: loss_delay.sh PINGTOOL_CLI" >&2
    exit 2
fi
cli=$(realpath "$1")

if [ "${PINGTOOL_NETNS_INNER:-}" != 1 ]; then
    if ! unshare -rn true 2>/dev/null; then
        echo "SKIPPED: this machine does not permit user namespaces (unshare -rn)." >&2
        exit 77
    fi
    if ! command -v tc >/dev/null; then
        echo "SKIPPED: tc (iproute2) is missing." >&2
        exit 77
    fi
    PINGTOOL_NETNS_INNER=1 exec unshare -rn sh "$0" "$cli"
fi

ip link set lo up
echo "0 0" > /proc/sys/net/ipv4/ping_group_range

unshare -n sleep 60 &
peer=$!
trap 'kill $peer 2>/dev/null || true' EXIT
sleep 0.2
ip link add veth0 type veth peer name veth1
ip link set veth1 netns "$peer"
ip addr add 10.9.0.1/24 dev veth0
ip link set veth0 up
nsenter -t "$peer" -n sh -c 'ip link set lo up; ip addr add 10.9.0.2/24 dev veth1; ip link set veth1 up'

if ! tc qdisc add dev veth0 root netem loss 10% delay 20ms 2>/dev/null; then
    echo "SKIPPED: tc netem did not start. Load the module with: sudo modprobe sch_netem" >&2
    exit 77
fi

dir=$(mktemp -d)
for i in 1 2 3 4 5 6 7 8 9 10; do
    echo "10.9.0.2,host $i,100"
done > "$dir/hosts.csv"
"$cli" run --hosts "$dir/hosts.csv" --duration 11.5 > "$dir/table" 2> "$dir/err"

# The last table has 10 rows: STATE TARGET IP RTT AVG10 LOSS SENT RECV LOST REASON.
tail -n 10 "$dir/table"
result=$(tail -n 10 "$dir/table" | awk '
    { loss += $6; rtt += $5; n += 1 }
    END { printf "%.2f %.2f", loss / n, rtt / n }')
loss=${result% *}
rtt=${result#* }
echo "mean loss window: $loss %, mean Avg 10: $rtt ms"
rm -rf "$dir"

status=0
if ! awk -v x="$loss" 'BEGIN { exit !(x >= 7 && x <= 13) }'; then
    echo "FAILED: the loss window is not 10 % plus or minus 3 %" >&2
    status=1
fi
if ! awk -v x="$rtt" 'BEGIN { exit !(x >= 19 && x <= 21) }'; then
    echo "FAILED: the RTT is not 20 ms plus or minus 1 ms" >&2
    status=1
fi
[ "$status" -eq 0 ] && echo "ok: loss and RTT are in the limits"
exit "$status"
