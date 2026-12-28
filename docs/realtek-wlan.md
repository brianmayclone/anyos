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
- Open networks and WPA2-Personal. No WPA3.
- The driver reads the interrupt status from its thread. MSI is not used.
- PCIe settings beyond the first 256 bytes of configuration space are not
  reached, so the driver leaves the link power settings as the firmware set
  them.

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

## rtw88 assessment (#1898)

The separate Linux v6.12 PCI sources cover 10EC:B821/C821 (RTL8821CE),
10EC:B822 (RTL8822BE) and 10EC:C822/C82F (RTL8822CE). No rtw88 driver
is registered here. The selected PCI sources and headers offer BSD-3-Clause.
Before a port, check the following includes against the common compatibility
layer and recheck all enabled translation units and firmware licenses.

| Header under review | Calls or types to check |
| --- | --- |
| asm/byteorder.h, linux/bcd.h | byte order conversions, bcd2bin |
| linux/bitops.h | DECLARE_BITMAP, find_first_bit, find_first_zero_bit |
| linux/interrupt.h | irqreturn_t, devm_request_threaded_irq, devm_free_irq |
| linux/vmalloc.h | vmalloc, vzalloc, vfree |
| linux/debugfs.h, linux/seq_file.h | debugfs_create_dir, debugfs_create_file, seq_printf, seq_puts when debugging is enabled |

Some helpers already exist under other headers. Check the build configuration
before adding any compatibility code.
