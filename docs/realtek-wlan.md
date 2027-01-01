# Realtek WLAN

The RTL8922AE runs the Realtek `rtw89` driver from Linux under its BSD
license. The driver needs no boot menu entry. `wifi status` shows its state.

| Part | Place |
| --- | --- |
| Vendor driver | `third_party/rtw89` |
| Memory, timers, packets, PCI and the station core it expects | `drivers/compat` |
| Kernel worker, scan, connection and network interface | `drivers/network/wlan` |
| WPA2 handshake and encryption | `drivers/network/wifi`, shared with Intel |

One kernel thread owns the driver and one 8 MiB DMA area. The driver starts
only while DMA remapping is off.

## Limits

- 802.11a/b/g rates in 20 MHz. No 802.11n, ac, ax or be rates.
- No radar channels and no 6 GHz. On 5 GHz the station transmits only on a
  channel where it has heard an access point.
- Open networks, WPA2-Personal and WPA3-Personal. WPA3 and protected
  management frames were checked against hostapd on the host, not with a card.
- The driver reads the interrupt status from its thread. MSI is not used.
- PCIe settings beyond the first 256 bytes of configuration space are not
  reached, so the driver leaves the link power settings as the firmware set
  them.

## DMA addresses

The adapters form 32-bit DMA addresses unless their driver asks for more. The
kernel looks for an area below 4 GiB, first anywhere and then in the low zone.
The layer refuses every other address, so a start fails instead of writing to
foreign memory. `tests/drivers/realtek/software_scan.c` checks the limit with a
synthetic driver. No card has run with this change yet.

## Test with a physical card on Linux

`tests/drivers/wlan` runs the same driver from a user process. The card has
to be bound to `vfio-pci`, and the user needs access to its group. `vfio.c`
starts the card and scans. `station` joins a WPA2 network, requests a DHCP
lease and compares echo replies from the gateway byte by byte. Neither
prints network names or addresses.

On 2026-12-22 a card joined a WPA2 network on 5 GHz five times in a row and
received 4999 of 5000 echo replies, all of them intact.

The same card, passed through to an anyOS VM with an unmodified boot, joined
the network from `wifi connect`, obtained a DHCP lease on `wlan0`, resolved
names and downloaded 20 MiB files. After `wifi disconnect` the wired adapter
took over again, and a second join succeeded.

On 2.4 GHz the access point arrives at -81 dBm, both here and with the Linux
driver on the same card. At this level most echo requests stay unanswered.
Nobody has measured the loss with the Linux driver, so a driver problem on
2.4 GHz is not ruled out. See
[#2012](https://github.com/brianmayclone/anyos/issues/2012).

## rtw89 sources (#1898, #1867)

The PCI tables in [Linux v6.12](https://github.com/torvalds/linux/tree/adc218676eef25575469234709c2d87185ca223a/drivers/net/wireless/realtek/rtw89)
accept these IDs without subsystem restrictions. The tables describe the
vendor driver. Device Manager offers B852 and C852 only for an explicitly selected test
boot. B85B is excluded from selection, startup and resume. RTL8922AE keeps
its automatic path unless a Windows package claims it or another adapter
has been selected for a trial.

| Adapter | PCI vendor and device | PCI source | Firmware in /System/Drivers/wifi |
| --- | --- | --- | --- |
| RTL8852BE | 10EC:B852, 10EC:B85B | rtw8852be.c | rtw8852b_fw-1.bin |
| RTL8852CE | 10EC:C852 | rtw8852ce.c | rtw8852c_fw-1.bin |
| RTL8852AE | 10EC:8852, 10EC:A85A | rtw8852ae.c | rtw8852a_fw.bin |
| RTL8852BTE | 10EC:B520 | rtw8852bte.c | rtw8852bt_fw.bin |
| RTL8851BE | 10EC:B851 | rtw8851be.c | rtw8851b_fw.bin |
| RTL8723DE (rtw88) | 10EC:D723 | rtw8723de.c | rtw8723d_fw.bin |
| RTL8922AE | 10EC:8922 | rtw8922ae.c | rtw8922a_fw-1.bin |

The BE and CE files are unchanged upstream sources. Each C file and header
offers GPL-2.0 OR BSD-3-Clause. anyOS uses the [BSD-3-Clause license](../third_party/rtw89/LICENSE).
The [SHA-256 inventory](../third_party/rtw89/linux-v6.12.sha256) lists the
upstream files. The offline check pins the two [existing local changes](../third_party/ORIGINS.md#rtw89)
separately. The PCI adapters use the existing anyOS station and platform
code in drivers/compat. The system registry, driver selection and fallback
remain independent of this source import. B85B is a table match only.
Existing B852 receive diagnostics and Windows driver selection are separate.

Firmware comes from [linux-firmware 20250917](https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/refs/tags/20250917/rtw89/).
Keep the binaries unchanged and include the [Realtek redistribution terms](../sysroot/System/Drivers/wifi/LICENCE.rtlwifi_firmware.txt).
The BE checksum is in kernel/src/drivers/network/rtw89/firmware.sha256.
The AE and CE checksums are in drivers/network/wlan/firmware.sha256. For CE verify
SHA-256 `95e4226f7a4c2a506a5ea2bb8b6247842dd12fc312639750881c5bfdec7bbec5`
before staging. A local checksum check alone cannot establish image contents.

Run `python3 tests/drivers/realtek/firmware.py DIRECTORY` on a directory
containing all three bundles. The offline check verifies the hashes, ranges
and normal firmware entries for each chip revision in these files. The
20250917 bundles report 0.29.128.0 for B, 0.27.122.0 for C and 0.35.41.0
for A (8922). Only 8852B uses the NORMAL_CE type in this set.

## Reproduction and limits

Run `bash tests/drivers/realtek/run.sh` from the tree. The fixture links the
PCI tables and station against the system registry. It checks matching, foreign
vendors, both firmware name requests with no firmware available, a missing
BAR2 and allocation balance on two consecutive attempts per device.
It supplies an in-memory DMA pool with a synthetic bus address and no radio.
It cannot verify a successful start, scanning,
association or recovery on a card.

The x86-64 kernel build (0.6.7873, 6b3af73e13 with the compatibility
header from 7bb1256197) compiled all eleven new objects. The host test
of the rounding and clock helpers from 7bb1256197 passed. Without a DMA
pool the initial CE fixture failed its mask check before reaching BAR2.
With the pool, ff6ca72587 passed for all four IDs, both linked to the
kernel WLAN archive and compiled from source. All 16 attempts returned
-EIO at the absent BAR2 and left zero outstanding host allocations.
No device was started in a VM or on hardware during these checks.

Keep automatic selection off for new chips pending a physical test of the
exact chip. Record the subsystem, firmware and OS version when checking
scan, WPA2, DHCP, traffic, reconnect, suspend, resume and driver fallback.
The older RTL8922AE PCI passthrough test on anyOS 0.4.3417 exercised a
physical card. WPA2 on 5 GHz worked. Loss at -81 dBm on 2.4 GHz remains
open (#2012). This result does not cover the new adapters.

## RTL8821CE, RTL8822BE and RTL8822CE (#1898)

These adapters use the Linux `rtw88` driver under its BSD license, in
`third_party/rtw88`, on the same station layer. No card has been tried yet.
They start only after an explicit choice for one start in Device Manager.

What differs from `rtw89`:

- The firmware may leave the scan to the system. The layer then visits every
  permitted channel for 120 ms and only listens. A usual beacon interval is
  102.4 ms.
- The driver learns of the access point when it is associated, not before.
- It calibrates the radio for a channel before the first frame there.
- The adapters form 32-bit DMA addresses. The kernel looks for memory below
  4 GiB, and the layer refuses any other address. This also covers `rtw89`.

The firmware files `rtw8821c_fw.bin`, `rtw8822b_fw.bin` and `rtw8822c_fw.bin`
come from linux-firmware 20250917, with the checksums in
`drivers/network/wlan/rtw88.sha256` and under the same Realtek terms as above.
Without its file an adapter does not start.

`bash tests/drivers/realtek/run.sh` runs the driver against absent and silent
registers and the station layer against a synthetic driver. It needs neither
firmware nor network. It cannot show that a radio works.

## rtw88 checks (#1898)

The separate Linux v6.12 PCI sources cover 10EC:B821/C821 (RTL8821CE),
10EC:B822 (RTL8822BE) and 10EC:C822/C82F (RTL8822CE). The selected PCI sources and headers offer BSD-3-Clause.

Run the host check with a local copy of the
[Linux v6.12 rtw88 directory](https://github.com/torvalds/linux/tree/adc218676eef25575469234709c2d87185ca223a/drivers/net/wireless/realtek/rtw88).

```sh
bash tests/drivers/realtek/rtw88.sh "$linux/drivers/net/wireless/realtek/rtw88"
```

The check stages twelve C files and 24 headers and verifies their hashes.
Clang compiles each chip module, its register tables and its PCI driver.
It also compiles the firmware command, TX and RX modules and both
compatibility objects with the kernel target flags. A partial link with LLD must define all three chip descriptions and PCI
entry points and resolve references to chip-specific symbols. Common MAC
and PCI transport functions remain external.

A separate executable links the PCI tables to the anyOS station matcher.
It uses stand-in chip descriptions and checks that every PCI entry points
to the expected chip and accepts arbitrary subsystem IDs.
The Realtek probe callbacks abort if invoked. The test scans every device number for
vendor 10EC with two subsystem pairs and repeats the negative check for
vendor 8086. Only the five IDs above may match. D723 belongs to a different
driver outside this test registry.

The host clock also exercises timer replacement and cancellation, repeated
interrupt wakeups, and a timeout without an interrupt. These checks cover
the single worker used by the compatibility layer. They do not exercise
firmware upload, DMA or the radio.

The host test queues synthetic firmware requests and changes the source
name after submission. A probe wait services the queued reads. Missing files
and allocation failures during the read each deliver one null result.
Failure to allocate the request itself returns immediately without a callback.
The test releases successful results and checks the allocation count. It also
checks binary network names with embedded zeros and different lengths.

A synthetic PCI driver registers a station and times out during start with
two requests pending. On both attempts, `wlan_close` delivers one null
result per request before removal. It rejects retries during shutdown and
leaves unrelated work for the next poll. The host checks that all allocations
are released. A timeout without shutdown still permits the next poll to
deliver the requested file.

The caller must keep the callback context alive. A driver whose probe fails
before registration must finish its own pending requests before freeing that
context. The full port still needs station and queue callbacks, regulatory
handling and PCI power management. Review the licenses of all enabled files
and firmware before distribution.

### Station interruption

The worker checks for stop and link loss around the vendor join, management
send, association and authorization callbacks. It checks again before
publishing port authorization. The callback checks leave both signals for
the worker loop. A separate restart flag survives ordinary link loss
and is cleared before opening the next device session. Stop takes priority.
The worker ends a connection on ordinary link loss and permits another join.
A restart request ends the device session. The standalone
`tests/drivers/wlan_events.rs` fixture simulates both callback orders,
a pending request at open, connection polling, scan cancellation and stop.
The fixture tests the join callback after ordinary loss without a real radio.
Scan and join check the same stop and restart flags as the worker before
accepting requests under the radio lock. The fixture checks this predicate
while stopping and after reset. It does not simulate concurrent callers.

The worker checks the active online connection before removing each queued
packet. A pending loss or stop also blocks submission of the final management
frame. The host and LXE fixture `tests/drivers/wlan_tx.rs` simulates these
signals and a connection change during the first send. It checks that the
next packet remains queued, that an immediate refusal returns its credit
and that the in-flight limit holds. It does not exercise hardware DMA or
withdraw packets already handed to the driver.

Each join advances a nonzero 32-bit transmit cookie on the station worker.
A late completion carrying an earlier cookie cannot consume the new
connection's credit or change its failure count. The host and LXE fixture
delays both success and failure across a join. It also checks that
a report without outstanding packets cannot increment or clear the
failure count and that the cookie counter skips zero on wraparound.
Duplicate reports while other packets remain pending are indistinguishable.
It assumes one completion
per tracked packet and does not cover cookie reuse after wraparound or
a device assigning an old report to a new packet.

The standalone `tests/drivers/wlan_transition.rs` fixture injects each signal
before and inside all four callbacks. It checks that an interrupted step
does not publish association or open the transmit queue. Six additional cases
simulate the network selection callback and clock. If the network layer
remains busy for 500 ms, the worker ends this attempt and leaves the adapter
available for a new request. Acceptance at the deadline still succeeds.
The network layer may retain a preferred wired connection. This fixture
does not exercise the physical radio or real network switching.

### Worker allocation

A failed worker allocation used to leave a PCI binding with no worker to
remove it. Startup now reports failure and removes the binding before
releasing the device claim. The standalone `tests/drivers/wlan_binding.rs`
fixture uses simulated scheduler and HAL calls on the host and in LXE.
It checks rollback, retry, an occupied slot and subsequent reuse. It does
not exercise scheduler memory pressure or concurrent driver replacement.

Stop checks the PCI address and signals the worker under the same lock.
Release clears the signal before a replacement can claim the slot. On
timeout only the latest caller can withdraw its request. The binding
fixture models a replacement before the first caller wakes and uses two
threads to check that an older timeout preserves a later request.
It uses simulated PCI devices and pauses.

The binding fixture also checks the status reported by an idle slot with
missing DMA topology. Once a worker owns the slot, a rejected probe for a
second device leaves both the active name and connection status intact.

Suspend saves the PCI device together with the DMA topology published
for that binding. The fixture uses distinct topology labels for a second
adapter that starts before wake. It checks both release before wake and
an occupied slot at wake. The saved pair is consumed once. The model
does not exercise physical suspend or DMA remapping hardware.
A repeat suspend callback with no active worker keeps the saved pair until
wake. The fixture checks this sequence and an idle suspend after consumption.
It deliberately invokes the callback twice without assuming that the system
power manager normally does so.

### Session recovery

A stop during a retry pause used to break only the sleep loop. The worker
now checks stop before the initial attempt and every retry. The standalone
`tests/drivers/wlan_recovery.rs` fixture exercises the worker loop with mock
sessions and PCI resets on the host and in LXE. It checks stop before
dispatch, during the first and last sleep of each interval and the four
attempts allowed without stop. An already entered session can still run.
If DMA remapping is active or another radio is already attached, the worker
keeps the retry schedule and skips PCI reset. The fixture checks each
condition alone and both together, then restores normal session attempts.
This covers the checks before session entry. A later failure to attach
after the device has opened still follows device recovery.

### Data interface cleanup

Settings locate an adapter by its registered MAC address. A disabled
interface therefore remains registered after disconnect so it can be
enabled again. The worker still switches away from a disabled primary.
Before the next join the enabled slot can be released normally. Worker
exit removes even a disabled slot. A new worker inherits the radio's
disabled state. On idle polls it registers the current MAC as a secondary
interface if the slot is empty. This keeps the settings switch reachable
without requiring a join. An occupied slot delays registration until a
later poll. Only the settings switch can enable the radio again.
The slot model simulates worker exit and return with the same MAC and
a replacement MAC, including a foreign owner in between. The separate
binding model exercises rest and wake. Neither runs the settings UI or
suspends physical hardware.

A join can end before this worker registers a data interface. Cleanup
checks the registered name before requesting a switch away from WLAN.
The single worker retries cleanup before registration because a busy
receive path can keep the old primary registered after the 500 ms limit.
A still occupied slot rejects the new attempt.
On worker exit the driver keeps its device claim and retries with sleeps
until its data slot is clear. If RX stays busy, the stop caller can time
out and report failure. The worker continues cleanup independently.
The host and LXE fixture holds RX busy for 1.2 simulated seconds and checks
registration of a different driver after exit without another local join.

The standalone `tests/drivers/wlan_slot.rs` fixture models a foreign primary,
a busy primary followed by release, an empty slot and a secondary interface.
It assumes a unique driver name and does not model concurrent replacement
between the name check and network switching.

### Scan cleanup

The worker keeps raw beacons for association only when the network manager
accepts the corresponding scan result. The management fixture exercises a
rejected transmitter address, replacement at the cache limit and a late
frame after scan completion. It uses synthetic frames without radio I/O.
This driver joins on the frequency stored with the received frame. If the
DS element advertises another channel, the observation is skipped in both
caches until a matching frame arrives. With no DS element the receive
channel still applies. Other drivers retain their existing channel policy.
Scan and association use the same exact frequency conversion. Off-grid
MHz values no longer round down to a channel that the vendor lookup cannot
find at that frequency. The fixture checks all 16-bit values against the
inverse grid including 2484 MHz. This does not expand the set of channels
allowed for association.

During one scan, a missing signal measurement can reuse a previous value
only for the same BSSID, channel, security and resolved SSID. A hidden
beacon can retain a previously learned name. A changed name, including a
different length with trailing zero bytes, starts without a measurement.
The management test checks that a measured candidate wins in this case.

A disabled adapter rejects new scans. The worker checks the enabled flag
again before dispatch and during polling. It keeps the queued generation
for completion and requests cancellation of an outstanding scan if it
observes disable. Re-enabling the adapter preserves cancellation until a
new scan is queued. The host and LXE fixture toggles the adapter before
dispatch and inside a poll, then retries with a new generation. It does
not simulate the settings UI or radio power switching.

The synthetic station accepts a scan and leaves its cancellation unanswered.
The compatibility layer retains the request and its channel list through
driver removal. Closing the adapter releases both even if completion never
arrives. After reopening, the test fails each scan allocation in turn,
checks the allocation count and then completes a fresh scan.
A completion from another hardware instance or with no pending scan is ignored.
The callback carries no request ID, so a late callback on the same hardware
during a later scan cannot be distinguished by this check. This also applies
if the allocator reuses the same hardware address.

The worker completes a scan rejected with `-ENOMEM` with an empty list.
A later explicit request may scan again. The worker skips a superseded
request before calling the driver. Other start errors and a missing
completion after cancellation still end the worker. The standalone
`tests/drivers/wlan_scan.rs` fixture exercises these paths with simulated
time and callbacks. A single poll spans both deadlines in the fixture.
Completion in that poll avoids cancellation. Completion during cancellation
also keeps the worker running. Both timeout paths drain the last frame
while the request is current. The worker checks cancellation before each
batch, including completion from a poll or cancellation callback. The
fixture checks late frames after disable, stop and restart, followed by
normal delivery on retry. This does not retract earlier results or stop a
batch already being processed.
A pending stop or restart prevents another scan from starting. During an
active scan the worker requests cancellation once and keeps polling until
completion or the existing timeout. The outer worker handles the signal.
The fixture delivers each signal during the first poll and acknowledges
cancellation on the next one. Its simulated clock measures no hardware latency.

### Transmit reports and receive lookup

The host executable links the upstream transmit report handler from
`tx.c`. A synthetic station submits a packet with a tracking cookie. A
buffer copy leaves the cookie on the original. The two report formats
are exercised with reordered, unknown and duplicate sequence numbers.
When the upstream timer purges the queue after 500 ms, the host receives
one negative result. A late report for the purged sequence delivers no
second result. Discarding an untracked packet produces no notification.

The receive checks cover the compatibility helpers. Peer lookup requires
the selected station, peer address and, when provided, the local address.
Channel lookup uses the DS element first and falls back to a complete HT
Operation element on the supported bands. The RX module is compiled but
no packet travels through a physical receiver. Reuse of a sequence number
or a tracking cookie across a reconnect remains untested.

### Channel setup rollback

The synthetic station in tests/drivers/realtek/reports.c fails each of
19 allocations (channel context, station and 17 transmit queues) before
any channel callback. It then rejects channel registration and interface
assignment in turn. Only successful registration requires removal. Failed
assignment leaves no interface to unassign. The test checks callback counts
and outstanding allocations after each failure, then joins, sends a tracked
frame and leaves on the same open interface.

The model starts on 2437 MHz, rejects 2412 MHz and checks that both software
channel definitions refer to the previous channel. A retry selects 2412 MHz.
A separate configuration rejection checks restoration outside the join path.
The same scenario ran as a static Linux executable under LXE on anyOS
0.6.8685. The callbacks simulate the driver. This test cannot confirm the
physical tuning of a radio after a failed assignment.

After channel assignment, the model rejects each of the four transmit
queue configurations in turn, then rejects the initial station transition.
Each failure releases the channel binding and removes the channel once.
The test checks the previous channel, network name, beacon settings and
allocation count before retrying. No link notification is expected until
the station has been accepted. These checks cover software state only.

### Association ID lifetime

The synthetic station reuses one open interface for four joins. Rejection
of AUTH or ASSOC clears the proposed ID on the station and interface
before returning the error. The last accepted state still determines
which transitions are needed on leave. If authorization fails after
association, the ID is cleared during leave, before the disassociation
notification. A final successful join and leave checks the same cleanup.
The host and LXE fixture use synthetic state transitions without a radio.
