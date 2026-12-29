# LXE service at an idle desktop (#2532)

The request loop keeps its 25 ms delay while a run, tracked process or
writer is present. After two seconds of inactivity it waits 50, then 100
and finally 150 ms between checks. The once-per-second maintenance check
now uses elapsed guest time and limits the sleep to the next deadline.
Counting 40 iterations at the longest interval would take six seconds.

## Guest test

Use the [same two-overlay procedure](keyringd.md#repeating-the-comparison)
with the three unmodified services from 3ffb25e207 in the reference and
only lxed replaced in the second VM. Use the same 0.6.8166 diagnostic
kernel on the 0.6.7900 image. After the five idle minutes, run the
[first response probe](first_response.rs). PING times include the
client's 20 ms polling interval.

In an otherwise unused disposable VM, run [the lease probe](lxed_lease.rs)
with the standard guest probe builder and no extra libraries. It checks
one active run after BEGIN_RUN and STATUS, then zero after END_RUN, with
3051 ms before each request. It checks the response every 2 ms. The
measured run used this lease routine before testing the print queue in
the same process.

| lxed | Reference | Longer idle intervals |
|---|---:|---:|
| Deadline wakes in 300 s | 11931 | 2108 |
| Other wakes | 0 | 0 |
| First PING, min / median / max (ms) | 20 / 20 / 40 | 20 / 70 / 140 |
| Follow-up PING, min / median / max (ms) | 20 / 20 / 40 | 20 / 20 / 40 |
| BEGIN_RUN / STATUS / END_RUN (ms) | 96 / 24 / 24 | 70 / 2 / 24 |

All ten PING pairs per run stayed within 250 ms. The first AXE process
started at guest time 3179 ms and exited at 3183 ms in the reference.
The corresponding times were 1139 and 1146 ms in the changed run. Both
exits returned zero. These timestamps do not measure Android app readiness.

The reference logged desktop pauses of 435 and 530 ms. The changed run
logged none. Neither logged a spin timeout. The earlier failed reference
remains separate under #2563. A host simulation checked the one-second
deadline across clock wrap and the short interval for each of the three
active states. The VM exercised a run lease only. No physical power
measurement was made.
