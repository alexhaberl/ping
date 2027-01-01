---
id: P05
title: M4 ICMP errors, TTL and DF, IPv6, continuous resolve
status: done
---

## Goal
The engine reports ICMP errors, honors TTL and DF per host, supports IPv6 completely, and re-resolves names.

## Exit criteria
- The netns tests for loss, delay, unreachable, and permission pass.

### Verification

- The [Linux network namespace job](https://github.com/alexhaberl/ping/actions/runs/53075193371/job/164351759117) ran with `PINGTOOL_NETNS_STRICT=1`. All four cases passed with no skips. The fork included the route isolation from [#4](https://github.com/scuq/ping/pull/4).
- Both datagram and raw sockets reported the expected ICMP errors. The permission check returned exit status 2. Mean loss was 10.00% (required 7 to 13%) and mean RTT was 20.00 ms (required 19 to 21 ms).
