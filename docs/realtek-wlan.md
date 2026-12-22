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
