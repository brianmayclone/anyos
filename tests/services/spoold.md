# Print service at an idle desktop (#2532)

After two seconds without requests, uploads or an active worker, the
interval between checks grows from 30 to 60, 120 and finally 180 ms.
A handled request starts the next iteration immediately. An empty check
during upload still sleeps 2 ms and an active print worker keeps 30 ms.

## Guest test

Use the [two-overlay procedure](keyringd.md#repeating-the-comparison)
on 0.6.7900 with the private 0.6.8166 kernel. Use all three services from
3ffb25e207 in the reference and replace only spoold in the second VM.
After five idle minutes, run [the first response probe](first_response.rs)
and check all ten GET_PRINTER pairs against 250 ms per query.

Run [the print probe](spool_activity.rs) as root in a disposable guest
with no configured printer. Build with the standard guest probe builder
and no extra libraries. The measured runs executed the same print routine
after [the lease probe](lxed_lease.rs) in one process. It waits 3093 ms
after configuring a local TCP listener, uploads 106496 bytes, checks the
held state and cancels. It then releases two small jobs in succession.
Each SPOOL line gives milliseconds from release to the PostScript header
and additional milliseconds until the client observes Sent.

| spoold | Reference | Longer idle intervals |
|---|---:|---:|
| Deadline wakes in 300 s | 9944 | 1667 |
| Other wakes | 0 | 0 |
| First GET_PRINTER, min / median / max (ms) | 4 / 23 / 30 | 18 / 99 / 178 |
| Follow-up GET_PRINTER, min / median / max (ms) | 6 / 6 / 18 | 4 / 8 / 18 |
| Upload (ms) | 40 | 74 |
| First job, header / additional delay (ms) | 31 / 58 | 31 / 58 |
| Second job, header / additional delay (ms) | 32 / 58 | 32 / 58 |

All query pairs passed. The reference logged desktop pauses of 435 and
530 ms. The changed run logged none. Neither logged a spin timeout.
The earlier failed reference remains separate under #2563. These are
scheduler counts and guest timings with a loopback sink. Physical printing
and battery consumption remain untested.
