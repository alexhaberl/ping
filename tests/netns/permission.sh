#!/bin/sh
# permission.sh - make sure that pingtool-cli stops with exit status 2 without ICMP permission.
#
# Usage: tests/netns/permission.sh PINGTOOL_CLI
#
# The script makes a user and network namespace with unshare -rn. In it,
# net.ipv4.ping_group_range is "1 0" (no group can open a ping socket), and the script
# removes the capability CAP_NET_RAW (no raw socket). pingtool-cli run must then stop with exit status 2
# and an error text that gives the fix.
#
# Exit status:
#   0  pingtool-cli stopped with exit status 2 and the text of the fix.
#   1  pingtool-cli did something else.
#   2  Usage error.
#   77 The machine does not permit user namespaces, or setpriv is missing (skip).

set -eu

if [ $# -ne 1 ]; then
    echo "Usage: permission.sh PINGTOOL_CLI" >&2
    exit 2
fi
cli=$(realpath "$1")

if [ "${PINGTOOL_NETNS_INNER:-}" != 1 ]; then
    if ! unshare -rn true 2>/dev/null; then
        echo "SKIPPED: this machine does not permit user namespaces (unshare -rn)." >&2
        exit 77
    fi
    if ! command -v setpriv >/dev/null; then
        echo "SKIPPED: setpriv (util-linux) is missing." >&2
        exit 77
    fi
    PINGTOOL_NETNS_INNER=1 exec unshare -rn sh "$0" "$cli"
fi

ip link set lo up
# A new network namespace has the range "1 0": no group can open a ping socket. Group 1 is
# not mapped in this user namespace, so the file shows the unmapped value 65534. The script
# cannot write "1 0", but the default is the same.
cat /proc/sys/net/ipv4/ping_group_range

dir=$(mktemp -d)
echo "127.0.0.1" > "$dir/hosts.csv"
set +e
# Without CAP_NET_RAW in the bounding set, the process has no raw socket permission.
setpriv --bounding-set -net_raw --inh-caps -net_raw \
    "$cli" run --hosts "$dir/hosts.csv" --duration 1 > "$dir/out" 2> "$dir/err"
code=$?
set -e
cat "$dir/err"
rm -rf "$dir/hosts.csv"

status=0
if [ "$code" -ne 2 ]; then
    echo "FAILED: exit status $code, expected 2" >&2
    status=1
fi
if ! grep -q "ping_group_range" "$dir/err" || ! grep -q "cap_net_raw" "$dir/err"; then
    echo "FAILED: the error text does not give the fix" >&2
    status=1
fi
[ "$status" -eq 0 ] && echo "ok: exit status 2 with the fix"
rm -rf "$dir"
exit "$status"
