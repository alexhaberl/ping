#!/bin/sh
# unreachable.sh - make sure that ICMP errors give DOWN with the ICMP reason.
#
# A reason in the checks is a basic regular expression for grep.
#
# Usage: tests/netns/unreachable.sh PINGTOOL_CLI
#        PINGTOOL_RAW=1 tests/netns/unreachable.sh PINGTOOL_CLI
#
# The script needs no root. It makes a user and network namespace with unshare -rn, and a
# second network namespace as a router. A veth pair connects the two namespaces:
#
#   host 10.9.0.1 (veth0) --- (veth1) 10.9.0.2 router
#
# The errors of the prohibit and unreachable routes have a limit of about 1 for each
# second for all hosts (net.ipv4.route.error_cost). The sysctl is not in a network
# namespace, so each route error has its own run with one host at an interval of 1.5 s.
#
# The router has these routes:
#   192.0.2.0/24     prohibit     -> ICMP "Packet filtered"
#   198.51.100.0/24  unreachable  -> ICMP "Destination Host Unreachable"
#   203.0.113.0/24   via veth1    -> with TTL 1: ICMP "Time to live exceeded"
#   203.0.113.128/25 MTU 1280     -> with DF and 1400 bytes: ICMP "Frag needed and DF set"
#
# Exit status:
#   0  All hosts have the expected state and reason.
#   1  A host does not have the expected state or reason.
#   2  Usage error.
#   77 The machine does not permit user namespaces (skip).

set -eu

if [ $# -ne 1 ]; then
    echo "Usage: unreachable.sh PINGTOOL_CLI" >&2
    exit 2
fi
cli=$(realpath "$1")

if [ "${PINGTOOL_NETNS_INNER:-}" != 1 ]; then
    if ! unshare -rn true 2>/dev/null; then
        echo "SKIPPED: this machine does not permit user namespaces (unshare -rn)." >&2
        exit 77
    fi
    PINGTOOL_NETNS_INNER=1 exec unshare -rn sh "$0" "$cli"
fi

# From here on, the script runs as root in its own user and network namespace.
ip link set lo up
# With PINGTOOL_RAW=1, the range stays "1 0" (the default of a new network namespace), so
# pingtool uses raw sockets. Root in the user namespace has CAP_NET_RAW for this namespace.
# Else only group 0 is mapped in this user namespace, and the range can contain only
# mapped groups.
if [ "${PINGTOOL_RAW:-}" = 1 ]; then
    expected_mode="ICMP raw socket"
else
    echo "0 0" > /proc/sys/net/ipv4/ping_group_range
    expected_mode="ICMP datagram socket"
fi

# The router is a second network namespace in the same user namespace.
unshare -n sleep 60 &
router=$!
trap 'kill $router 2>/dev/null || true' EXIT
sleep 0.2

ip link add veth0 type veth peer name veth1
ip link set veth1 netns "$router"
ip addr add 10.9.0.1/24 dev veth0
ip link set veth0 up
# Route only the test networks through the router. With a default route, reverse DNS
# queries to an off-link nameserver can use up the router's ICMP error budget before
# the probe that moves the host to DOWN.
ip route add 192.0.2.0/24 via 10.9.0.2
ip route add 198.51.100.0/24 via 10.9.0.2
ip route add 203.0.113.0/24 via 10.9.0.2

nsenter -t "$router" -n sh -c '
    ip link set lo up
    ip addr add 10.9.0.2/24 dev veth1
    ip link set veth1 up
    echo 1 > /proc/sys/net/ipv4/ip_forward
    ip route add prohibit 192.0.2.0/24
    ip route add unreachable 198.51.100.0/24
    ip route add 203.0.113.0/24 dev veth1
    ip route add 203.0.113.128/25 dev veth1 mtu lock 1280
'

dir=$(mktemp -d)
status=0

# Runs pingtool-cli for $2 seconds with the host list $1 and checks the events.
# Each further argument is "target state reason".
run_case() {
    hosts=$1
    duration=$2
    shift 2
    printf '%s\n' "$hosts" > "$dir/hosts.csv"
    "$cli" run --hosts "$dir/hosts.csv" --format jsonl --duration "$duration" > "$dir/events.jsonl" 2> "$dir/err"
    cat "$dir/err" "$dir/events.jsonl"
    if ! grep -q "^$expected_mode" "$dir/err"; then
        echo "FAILED: the backend is not \"$expected_mode\"" >&2
        status=1
    fi
    for case in "$@"; do
        target=${case%% *}
        rest=${case#* }
        state=${rest%% *}
        reason=${rest#* }
        if grep -q "\"target\":\"$target\",\"from\":\"[A-Z]*\",\"to\":\"$state\",\"reason\":$reason" "$dir/events.jsonl"; then
            echo "ok: $target $state $reason"
        else
            echo "FAILED: $target has no event to $state with the reason $reason" >&2
            status=1
        fi
    done
}

# The route errors, one host for each run, because all errors to one host share the limit.
# The first probe can get no error, because the limit starts with no tokens.
run_case "10.9.0.2,router
192.0.2.5,prohibit,1500" 6.5 \
    '10.9.0.2 UP null' \
    '192.0.2.5 DOWN "Packet filtered from 10.9.0.2"'
# The limit gives up to 5 errors after a pause of 5 s.
sleep 5
run_case "198.51.100.5,unreachable,1500" 6.5 \
    '198.51.100.5 DOWN "Destination Host Unreachable from 10.9.0.2"'

# Time exceeded. With icmp_ratelimit 0, the router sends each error. The kernel then sets
# the token count of the host to 0, which also stops the route errors. So this case is last.
nsenter -t "$router" -n sh -c 'echo 0 > /proc/sys/net/ipv4/icmp_ratelimit'
# After the first error, the kernel knows the path MTU, and the next sends fail locally.
run_case "203.0.113.5,ttl 1,,,,1
203.0.113.200,df,,,1400,,1" 4 \
    '203.0.113.5 DOWN "Time to live exceeded from 10.9.0.2"' \
    '203.0.113.200 DOWN "Frag needed and DF set[^"]*"'

rm -rf "$dir"
exit "$status"
