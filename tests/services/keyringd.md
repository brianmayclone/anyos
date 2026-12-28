# Keyring service at an idle desktop (#2532)

The service checks both the account RPC and its command pipe. A blocking
read on the pipe alone would miss account requests and the periodic retry
when the key is unavailable. The 2 ms interval after activity and the
20 ms interval after half a second stay in place. After two seconds of
inactivity the interval grows to 40, 80 and finally 100 ms. Each input
resets the clock after processing, including a slow batch of pipe requests.

## Repeating the comparison

Use two fresh overlays of the same installed image. Build all three services
from 3ffb25e207 for the reference. Replace only keyringd for the second
run. The test used four virtual CPUs, 4 GiB, anyOS 0.6.7900 (22acbee0c433)
and a private 0.6.8166 kernel based on 91d6796802 without #2546.

1. Sign in, leave the desktop empty and send no input. The diagnostic
   kernel counted scheduler enqueue_wake calls per thread in five one-minute
   windows from 60 through 360 seconds after boot. It separated expired
   deadlines from other wakes and printed the counters after the interval.
   All wakes matched the totals for the surviving threads. A stock kernel
   does not expose these per-thread counters.
2. After the idle measurement, run [the guest probe](first_response.rs)
   from Terminal. Build with tests/compat/guest_probe.py using build_probe
   with libraries=["libkeyring"]. For each pause in milliseconds the output
   gives round 0 (first) or 1 (follow-up), then elapsed milliseconds for
   keyring STATE, LXE PING and the configured printer query in that order.
   Round 1 follows the complete first round. Check both rounds against
   250 ms per query. The test does not retrieve any credentials.
3. After another three seconds open Internet Accounts on the empty VM.
   Check the normal access hint appears instead of a service error. Close
   without signing in. This checks the other request path without measuring
   its latency.

## Results

| keyringd | Reference | Longer idle intervals |
|---|---:|---:|
| Deadline wakes in 300 s | 14906 | 3000 |
| Other wakes | 0 | 0 |
| First STATE, min / median / max (ms) | 4 / 12 / 22 | 2 / 47 / 94 |
| Follow-up STATE, min / median / max (ms) | 2 / 3 / 4 | 2 / 2 / 2 |

Ten pairs per run. Both account windows showed the normal hint. The
reference reported desktop pauses of 435 and 530 ms. The changed run
reported none. Neither run logged a spin timeout. An earlier reference
failed with two network lock timeouts (#2563) and is excluded from the
comparison. These are service wake counts in a VM. They establish neither
CPU idle residency nor battery savings or a worst-case latency guarantee.
