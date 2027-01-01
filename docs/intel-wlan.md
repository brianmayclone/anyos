# Intel PCIe WLAN preflight

[Issue #23](https://github.com/brianmayclone/anyos/issues/23) tracks radio bring-up.
The kernel can identify several Intel families and check the matching files on
the root filesystem. Normal boot leaves the radio inactive. The AX201
client test below requires explicit selection and physical validation.

| PCI vendor and device | MAC family | RF family | Packaged file | CPU sections | Paging data |
| --- | --- | --- | --- | --- | --- |
| 8086:2723 AX200 | 0x34 | 0x10a | iwlwifi-cc-a0-77.ucode | 14 + 15 | 585728 bytes |
| 8086:02f0 and 06f0 AX201 candidates | 0x35 | 0x10a | iwlwifi-QuZ-a0-hr-b0-77.ucode | 14 + 15 | 618496 bytes |
| 8086:34f0, 3df0, 4df0, 43f0 and a0f0 AX201 candidates | 0x33 step B or C, 0x35 | 0x10a | iwlwifi-Qu-b0-hr-b0-77.ucode, iwlwifi-Qu-c0-hr-b0-77.ucode or the QuZ image | see tests | see tests |
| 8086:2526 AC 9260 | 0x32 | 0x105 | iwlwifi-9260-th-b0-jf-b0-46.ucode | 4 + 4 | 241664 bytes |
| 8086:2725 AX210 | 0x42 | 0x10d | iwlwifi-ty-a0-gf-a0-77.ucode | 15 + 16 | 720896 bytes |
| AX211 candidates on 51f0, 51f1, 54f0, 7a70 and 7af0 | 0x37 | 0x10d | iwlwifi-so-a0-gf-a0-77.ucode | 15 + 16 | 749568 bytes |
| AX201 and AX203 candidates on the same IDs | 0x37 | 0x10a | iwlwifi-so-a0-hr-b0-77.ucode | 15 + 15 | 622592 bytes |
| AC 9560, 9461 and 9462 candidates on the IDs of the AX201 | 0x33, 0x35, 0x37 | 0x105, 0x108 | iwlwifi-Qu-b0-, Qu-c0-, QuZ-a0- or so-a0-jf-b0-77.ucode | see tests | see tests |
| AX101 candidates on the same IDs | 0x33, 0x35, 0x37 | 0x10c | the image of the AX201 | see above | see above |

For Comet Lake-LP, PCI ID 02f0 identifies the integrated controller. The
driver also checks the Intel subsystem, QuZ stepping and HR2 radio before
selecting the AX201 firmware. By default this path checks the package offline. It
does not start the radio or use the discrete AX200 power sequence.

Run `wifi status` for the matched family, packaged firmware check and live
hardware switch. The switch is read twice from CSR_GP_CNTRL after rechecking
the PCI function, BAR and D0 state. A transition or unavailable register
reports unknown. An unblocked switch does not imply a functioning radio.
Shared CNVi IDs require matching MAC and RF types. The GF4 variant is excluded.

## Try the built-in driver once

### ThinkPad P15s with AX201 (#1898)

1. Run `wifi status` in Terminal for a baseline. In Device Manager,
   select the Intel AX201 adapter. If the Wi-Fi test button is missing,
   stop here and report the anyOS version and adapter model.
2. Choose **Try the built-in driver once**, confirm **Try once** and approve
   the change. Wi-Fi may be unavailable during this test. Before rebooting,
   you can cancel with the back arrow and **Keep driver**. Otherwise restart,
   check for **Test for this boot** and run `wifi status` again.
3. Restart once more to return to the previous driver. Check whether Wi-Fi
   works as before and repeat `wifi status`.

For each stage, report the anyOS version and only the lines beginning with
`Intel WLAN:`, `Intel AX201`, `Radio startup`, `Initial beacons`, `State:` or `wifi:` if
present. Leave out SSID and BSSID. A package marked “not verified” may
mean the device failed its hardware checks before the file was read.
Use the specific reason on the `Intel WLAN:` line when present.
A completed first scan does not establish a connection. If the test boot stops, report the last visible error without
personal details and whether the next normal boot restored Wi-Fi.

The kernel checks the PCI location, revision, device and subsystem again.
Before starting a test it clears the request on disk and verifies the write.
Missing hardware, a changed identity, failure to clear the request or a
boot with `nodrivers` leaves the test off for that boot. If both saving a
request and rolling it back fail, the next boot may still see a request.
Check the selection again after a storage error. A failed Windows driver alone does not
authorize a test. See [the device call](syscalls.md#one-wi-fi-test-boot-on-x86-64)
and [the selection model](../tests/drivers/wifi_trial.rs). The model cannot
verify radio operation, storage durability or an actual reboot.

### Use it at every start

While the built-in driver is connected during such a test, the same button
offers it for every start. This also applies to the Realtek RTL8852BE and
RTL8852CE. The kernel notes each attempt on disk before it begins. The attempt
counts as successful when the radio has run for a minute, or until an orderly
shutdown before that. Otherwise the next start uses the previous driver until
somebody switches it on again. A radio that is gone for a minute later on counts
as a failure, too, and so may a radio switch on the computer. A computer that
always crashes later than a minute after its start tries the driver again each
time. Switch it off with `driverctl wifi-always off BUS SLOT FUNCTION`, or start
with `nodrivers`. The driver has not been fully tested on these adapters.

`driverctl wifi-always status BUS SLOT FUNCTION` shows the present state. The
model is in [wifi_lasting.rs](../tests/drivers/wifi_lasting.rs).

### Interrupted boot test (#1898)

The 0.6.7922 kernel and Device Manager ran on a private exFAT overlay of
0.6.7900 (22acbee0c433). The synthetic AX201 at 01:00.0 reported PCI
8086:02f0, subsystem 8086:0074, revision 1, class 028000, a 16 KiB BAR,
MAC revision 0x351 and RF ID 0x10a000. Other registers read as all ones.
The model provided no radio and no installed Windows driver.

1. Select the test, cancel it and select it again. The on-disk request
   changed from 16 bytes to zero and back to 16. The normal start verified
   API 77 without writing to the model's registers.
2. Restart with the same disk. The kernel committed an empty request before
   the model reported DMA busy. Stop the VM without a guest shutdown.
3. Check that the request is still empty and restart again. The driver
   staged 49 blocks without submission. The request remained empty.

This covers a failed startup followed by a VM interruption. Physical power
loss, disk failure and a Windows driver returning to service remain untested.

### AX201 dialog test (#1898)

Device Manager and kernel 0.6.7952 ran on a private overlay of anyOS
0.6.7900 (22acbee0c433) with the synthetic AX201 described above.
The test covered opening and dismissing the prompt, scheduling one test
boot and cancelling it. Each cancellation restored the original selection.

The review covered 36 German and 36 English screenshots in light and dark
mode at 100%, 150% and 200% scaling. At 200% the smaller window shortened
the search hint with an ellipsis. Both dialogs remained fully readable.
These checks cover the interface and the saved request. They provide no
evidence of radio operation or driver recovery on physical hardware.

### Two adapters requesting the same boot (#1898)

A second VM test used kernel and Device Manager 0.6.7952 on anyOS 0.6.7900.
Two simulated AX201 functions had the same PCI and subsystem IDs at
01:00.0 and 02:00.0. After scheduling 02:00.0 with `driverctl wifi-test 2 0 0`,
Device Manager rejected all six attempts to schedule 01:00.0. The exFAT
log showed a single 16-byte request. Cancelling the original request for
02:00.0 succeeded and left the file empty.

Six German screenshots showed the error and both buttons in light and
dark mode at 100%, 150% and 200%. This tests competing requests and the
error display. It does not simulate a disk failure or exercise a radio.

With the same two simulated adapters and kernel, six competing
`driverctl wifi-test 1 0 0` calls returned status 1 and advised cancelling
the scheduled test first. Only the original request was written and
`driverctl wifi-cancel 2 0 0` succeeded. The disk error message was not
exercised.

## Intel Wi-Fi installer test

Use an anyOS test ISO from revision ef82c4971 or later. Press Esc during
UEFI startup. Entry 12 requests receive-only scanning (`ax201=scan`).
Entry 13, **Intel Wi-Fi client test**, requests `ax201=client`.
Earlier installers could silently drop the client flag. The selection
applies to the current boot.

On the welcome screen, wait for the diagnostics. An AX200, AX210, AX211 or an
AX201 on a listed board that passes the firmware and board
checks can enable the Wi-Fi button. Choose a visible network
on a supported 2.4 or 5 GHz channel. The dialog offers WPA2-Personal
and open networks and does not save a profile. Open networks have
no link encryption. Use Scan again if the initial list is empty.
No disk installation is needed for this test.

USB and optical boot tests verified the flag. A simulated adapter
exercised scanning, WPA2 selection, masked input, joining and
disconnecting. The connected label reflects link state. Verify an IP
lease and actual network traffic separately on physical hardware.

### Station sequence

AX200, AX201, AX210 and AX211 use the same station code. The packaged AX200 and AX201
images list identical command versions, including the Qu images for Ice,
Tiger, Rocket and Jasper Lake. The MAC step selects the image, the chipset selects the crystal
latency. The discrete AX200 is reset without the CNVi power path,
takes its LTR value through a CSR and announces itself in the SoC
configuration. Its ACPI tables are looked up at the slot device below the
root port. The command versions and capability bits come from the packaged API 77
image. Structure sizes were compared with the Linux v6.8 iwlwifi headers.

- Startup configures Bluetooth coexistence and the crystal latency of the
  integrated controller before the first scan.
- The channel flags of the current regulatory profile decide where the
  station may transmit. A country proposed by the firmware is confirmed
  with MCC_UPDATE. An associated station ignores hints from beacons.
- An enabled ACPI WRDS profile sets the per-chain limits. A valid WGDS
  table adds the regional offsets. Without an enabled WRDS profile the
  radio keeps the limits from its own NVM. EWRD, PPAG and WTAS are not
  applied: they select alternative profiles, raise the antenna gain or
  relax the static limit. A malformed WRDS table still blocks transmission.
- AX210 and AX211 receive their platform NVM between ALIVE and the first
  command. They use TX_CMD v10, RX_MPDU v5, REDUCE_TX_POWER v6 and
  PER_CHAIN_LIMIT_OFFSET v5.
- The AX201 and AX203 of Alder and Raptor Lake start like the AX211, but their
  firmware reports an empty SKU and needs no platform NVM. Any other SKU ends
  the start. They keep REDUCE_TX_POWER v5 and PER_CHAIN_LIMIT_OFFSET v4,
  without fields for 6 GHz.
- The AC 9560, 9461 and 9462 of these chipsets start like the AX201 next to
  them. Of the commands in use, their images differ only in
  PER_CHAIN_LIMIT_OFFSET v2 with three regional profiles. The AX101 uses the
  images of the AX201 with the one chain its NVM reports. For all four the
  board number and the radio register must name the same radio.
- Not supported: the AC 9260 and the AC 9560 of Gemini, Coffee and Whiskey Lake,
  the AC 8260, 8265 and 7265 (older loader and transmit descriptors), and the
  BE200 (newer ones). Their start is a different sequence.
- Before AX210 a receive buffer may hold several packets. The driver walks all of them up
  to the end marker.
- Transmit queues are created with SCD_QUEUE_CONFIG v3, the version listed by
  the packaged images.
- The station joins channels 1 to 13, 36 to 48 and 149 to 165 when the
  current profile marks them active. Channels with radar detection stay
  out until the driver follows channel switches of the access point.
- TLC_MNG_CONFIG hands the legacy rates of the access point to the firmware,
  which selects up to 54 Mbit/s for data. Management and key exchange use
  the lowest basic rate. Up to 32 data frames are in flight.
- 802.11n and newer rates and aggregation are not implemented.
- WPA3-Personal and protected management frames were checked against hostapd
  on the host, not with a card.
- SESSION_PROTECTION reserves 900 ms on the channel of the access point.
  Authentication starts only after the firmware reports that the window
  is open.
- A frame without acknowledgement no longer stops the radio. Handshake
  frames are sent up to three more times, data is left to upper layers.
  The link ends after 48 consecutive losses.
- An associated MAC does not forward beacons. The driver uses the
  missed-beacon notification and disconnects after more than 16 in a row.
- The firmware of the computer may have used the card before anyOS starts. The
  driver ends that use, asks the management engine for the card for about two
  seconds, and clears a request to keep state over a reset unless it is locked.
  A radio switched off by hardware is still refused.
- After a cleanly stopped fault the worker reloads the firmware, at most
  three times in quick succession. It never repeats a join on its own.
  Lost ownership, thermal shutdown and unconfirmed DMA stops stay final.

The boot menu entries are a temporary test switch. Issue #23 stays open
until the radio starts during a normal boot without any menu selection.

If a Windows driver package was installed for the adapter and ends with an
error, the built-in driver starts as a client without a menu selection. The
ACPI limits for transmission are read during startup for this case too. This
takeover has not been seen on a physical adapter.

## Default boot sequence

1. Check the PCI network function, subsystem, revision, conventional
   capabilities, D0 power state and assigned non-prefetchable memory BAR.
   Skip powered-down devices. Reject known ambiguous 0x2526 subsystem
   variants. The [Intel PCI matching table](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/pcie/drv.c)
   illustrates why a device number alone is insufficient.
2. Map one cache-disabled page and read only CSR_HW_REV and CSR_HW_RF_ID.
   Both samples must be stable and match the expected pair. The
   [identity bit fields](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/iwl-csr.h)
   identify the MAC and radio types. No device register writes, bus-master
   enable, reset, NVM access, interrupt acknowledgement or MSI setup occur.
3. After mounting root, open only the selected file under
   `/System/Drivers/wifi`. Use the same bounded file reader as native video
   firmware. Check exact size and SHA-256 against the packaged revision,
   parse both CPU images, the paging signature section and contiguous
   page data. The [AC 9260](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/cfg/9000.c)
   and [AX200](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/cfg/22000.c)
   use separate file families. There is no fallback to another image.
4. Release the file and buffer. The boot diagnostic ends in
   `radio inactive`. The Ethernet driver retains its slot. The separate
   `wifi firmware` command checks file structure offline for all packaged
   images.

The digest detects divergence from the files already packaged in this
tree. Vendor signature verification and board compatibility are independent
prerequisites. Updating a packaged image requires reviewing its origin,
distribution terms, API, target family and layout before updating the pin.
No firmware bytes or private hardware identifiers are recorded.

## Opt-in firmware startup diagnostics

The private diagnostic build accepts `ANYOS_AX200_DIAGNOSTIC=1` in the
kernel Cargo build environment. The default release leaves this disabled.
A full rebuild of the kernel is needed when changing the build environment.

For PCI 8086:2723, the AX200 diagnostic checks ownership, D0, radio switch,
interrupt state and DMA translation. It refuses an active bus master, an
unknown mapping or active MSI/MSI-X. It builds the
[Gen2 context](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/iwl-context-info.h),
supplies the pinned firmware, starts the device processor and waits for
a valid ALIVE notification in a bounded polling loop. The interrupt bit
alone does not count as a successful boot. The diagnostic stops the device
afterwards. If a DMA stop cannot be confirmed it retains the affected pages
until reboot.

The separate kernel build option `ANYOS_IWL_GEN3_DIAGNOSTIC=1` selects
[Gen3 boot](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/iwl-context-info-gen3.h)
on AX210 and compatible AX211 adapters. It uses the IML section of the
verified firmware, the new transfer and completion descriptors and the
peripheral scratch area. It accepts a platform NVM record only if the
file digest, hardware type, radio type and all three SKU words match.
Firmware must acknowledge that record before the diagnostic succeeds.

Both paths have only been exercised with a register model. No physical
Intel WLAN adapter was available. The diagnostics send no association
requests and do not create an interface.

## Verification and next steps

```sh
out=$(mktemp -d)
rustc +stable --edition 2021 -O --test tests/drivers/intel_wlan.rs -o "$out/iwl"
# After the firmware staging step, include AX201 microcode and both PNVM files in the tests.
ANYOS_WIFI_DIR=build/sysroot/System/Drivers/wifi "$out/iwl" --include-ignored >"$out/result.log" 2>&1
```

The tests use synthetic PCI and CSR values, all packaged images and a
modified copy in memory. The AX200 tests check context offsets, DMA
boundaries, completion IDs, reported lengths, clock and firmware failures,
radio blocking and DMA quarantine. Physical firmware startup, board and
stepping compatibility, regulatory state, association, IP traffic and
recovery remain unverified.
