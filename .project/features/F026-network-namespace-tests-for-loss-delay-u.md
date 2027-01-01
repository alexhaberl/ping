---
id: F026
title: Network namespace tests for loss, delay, unreachable and permission
status: done
phase: P05
tags: [test]
decisions: [ADR-005]
files: [tests/netns/, .github/workflows/ci.yml]
---

## Goal
Integration tests against a real kernel path with known loss and delay.

## Requirements
- Spec: docs/spec.md section 10.2.
- Scripts use unshare -rn, a veth pair, tc netem loss 10% delay 20ms, and write ping_group_range inside the namespace.
- Unreachable: a prohibit route on the peer. Permission: ping_group_range '1 0' and no capability.
- The scripts skip with a clear message if sch_netem or user namespaces are not available. CI loads sch_netem.

## Acceptance
- Loss window is 10 % plus or minus 3 %. RTT is 20 ms plus or minus 1 ms.
- Unreachable gives DOWN with an ICMP reason. Permission gives exit status 2 from pingtool-cli run.
- Result on this machine (tests/netns/run-all.sh, no root):
  - unreachable with datagram sockets: passed (prohibit, unreachable, TTL 1, DF over MTU 1280).
  - unreachable with raw sockets (PINGTOOL_RAW=1): passed. This also tests the raw backend and its error path.
  - permission: passed. pingtool-cli run stopped with exit status 2 and the text with ping_group_range and cap_net_raw.
  - loss and delay: SKIPPED, because tc (iproute2) and sch_netem are not on this machine. The parsing and the limits of the script were tested with sample lines only.
- The strict CI job loads sch_netem, permits user namespaces and treats a skipped case as a failure. The [P05 verification](../phases/P05-m4-icmp-errors-ttl-and-df-ipv6-continuou.md#verification) covers all four cases.
- In a new network namespace, ping_group_range is '1 0', and a user namespace cannot write '1 0' (group 1 is not mapped). The permission test uses the default and removes CAP_NET_RAW with setpriv.
- CI run 45878208333 (ubuntu-latest, sch_netem loaded, user namespaces permitted, PINGTOOL_NETNS_STRICT=1): all 4 tests passed, none skipped. Also in run 45877658131.
- Loss and delay in CI (limits: loss 10 % plus or minus 3 %, RTT 20 ms plus or minus 1 ms): run 45878208333 gave a mean loss window of 10.90 % and a mean Avg 10 of 20.00 ms. Run 45877658131 gave 9.30 % and 20.00 ms.
- Unreachable in CI, with datagram and with raw sockets: DOWN with 'Packet filtered', 'Destination Host Unreachable', 'Time to live exceeded', and 'Frag needed and DF set' from the router.
- Permission in CI: exit status 2 with the fix.
