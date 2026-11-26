#!/bin/sh
# run-all.sh - run all network namespace tests.
#
# Usage: tests/netns/run-all.sh PINGTOOL_CLI
#
# A test with exit status 77 is skipped. If PINGTOOL_NETNS_STRICT=1, a skipped test is a
# failure, so that CI does not pass without the tests.
#
# Exit status:
#   0  All tests passed or were skipped.
#   1  A test failed, or a test was skipped with PINGTOOL_NETNS_STRICT=1.
#   2  Usage error.

set -u

if [ $# -ne 1 ]; then
    echo "Usage: run-all.sh PINGTOOL_CLI" >&2
    exit 2
fi
cli=$1
dir=$(dirname "$0")
failed=0
skipped=0

run() {
    name=$1
    shift
    echo "=== $name"
    "$@"
    code=$?
    case $code in
        0) echo "=== $name: passed" ;;
        77) echo "=== $name: skipped"; skipped=$((skipped + 1)) ;;
        *) echo "=== $name: FAILED with exit status $code"; failed=$((failed + 1)) ;;
    esac
}

run "unreachable, datagram sockets" sh "$dir/unreachable.sh" "$cli"
run "unreachable, raw sockets" env PINGTOOL_RAW=1 sh "$dir/unreachable.sh" "$cli"
run "permission" sh "$dir/permission.sh" "$cli"
run "loss and delay" sh "$dir/loss_delay.sh" "$cli"

echo "failed: $failed, skipped: $skipped"
if [ "$failed" -gt 0 ]; then
    exit 1
fi
if [ "$skipped" -gt 0 ] && [ "${PINGTOOL_NETNS_STRICT:-}" = 1 ]; then
    echo "PINGTOOL_NETNS_STRICT=1: a skipped test is a failure." >&2
    exit 1
fi
exit 0
