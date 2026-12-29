# Three services on an idle desktop (#2532)

With all three changes enabled together, the services woke on deadlines
6,766 times in five minutes, down from 36,781 (81.60% fewer). The first
request after a pause took longer. All 60 measured requests in each run
finished within 250 ms. These counts describe the three service threads.
They do not measure CPU sleep transitions or battery consumption.

## Setup

Follow the [two-overlay procedure](keyringd.md#repeating-the-comparison)
using four virtual CPUs, 4 GiB, the installed 0.6.7900 image (22acbee0c433)
and the same private 0.6.8166 diagnostic kernel based on 91d6796802
without #2546. Build all three services from 3ffb25e207 for the reference.
Replace all three together for the comparison. Their source files match
b99e0aaac2. The guest used the earlier image throughout.

Count deadline wakes from 60 to 360 seconds after boot without desktop
input. Each service had zero other wakes. The diagnostic counters for
all 50 surviving threads accounted for every wake in both runs.

| Service and separate test | Reference | Together |
|---|---:|---:|
| [keyringd](keyringd.md) | 14,906 | 2,999 |
| [lxed](lxed.md) | 11,931 | 2,100 |
| [spoold](spoold.md) | 9,944 | 1,667 |

## Response times and activity

After the idle interval run [first_response.rs](first_response.rs).
Each pause of 3,101 to 4,441 ms precedes two rounds of STATE, PING and
GET_PRINTER in that order. Check the LATENCY lines separately from the
probe's success marker. Values below are minimum / median / maximum in
guest milliseconds for ten samples per cell, including client polling.

| Query | Reference first | Together first | Reference follow-up | Together follow-up |
|---|---:|---:|---:|---:|
| STATE | 4 / 12 / 22 | 8 / 49.5 / 85 | 2 / 3 / 4 | 2 / 3 / 4 |
| PING | 20 / 20 / 40 | 20 / 100 / 160 | 20 / 20 / 40 | 20 / 20 / 40 |
| GET_PRINTER | 4 / 23 / 30 | 18 / 84 / 176 | 6 / 6 / 18 | 4 / 8 / 18 |

Run the [lease](lxed_lease.rs) and [printing](spool_activity.rs)
routines in sequence in a disposable guest with no configured printer.
The measured runs used one process for both routines.

- BEGIN_RUN, STATUS and END_RUN reported 1, 1 and 0 active runs. Times
  changed from 96 / 24 / 24 to 12 / 16 / 24 ms.
- The 106,496-byte upload took 40 ms in the reference and 66 ms together.
  The two loopback jobs delivered PostScript headers after 31 and 32 ms
  in the reference and 32 ms each together. The client saw Sent another
  58 ms later for every job. No physical printer was involved.
- After 3.2 seconds of quiet, Internet Accounts showed the normal access
  hint in both runs. No sign-in or separate account RPC timing was tested.

The reference logged desktop pauses of 435 and 530 ms. The combined run
logged none. Neither logged a spin timeout. An earlier reference failed
the same spin timeout check and remains a separate finding under #2563.
