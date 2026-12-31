# Native PCI Ethernet

The [PCI registry](../../kernel/src/drivers/pci_drivers.rs) selects adapters
by device ID and, where required, chip revision. Unknown Ethernet devices stay
available for a matching external package. A vendor ID alone does not determine
the register layout.

| Controller | Path | Verified coverage |
| --- | --- | --- |
| AMD Am79C970A | [PCnet-PCI II](pcnet/mod.rs) | Isolated guest, DHCP, link cycle, DNS and bidirectional ICMP after reconnect |
| Intel 82540EM and 82574L | [E1000](e1000/mod.rs) | Isolated guest, MAC, DHCP, link down and up |
| Realtek RTL8139C+ | [8139cp](rtl8139cp/mod.rs) | Isolated guest with PCI I/O BAR, DMA descriptors, DHCP and link events |
| Intel I210, I211, I225, I226 and chipset candidates | [Intel IDs](igc.rs) | Host checks of the ID list and simulated DMA only |
| Atheros AR8131, AR8132, AR8151, AR8152, AR816x, AR817x and Killer E2x00 | [Atheros driver](atheros/mod.rs) | Start sequence, link changes, errors, RX, TX and ring wrap against a register model |
| Broadcom BCM5722, BCM5723, BCM5754 to BCM5756, BCM5764, BCM5784 to BCM5787, BCM57760 to BCM57795 | [Broadcom driver](broadcom/mod.rs) | Start sequence of every family, speed and duplex, errors, RX, TX and ring wrap against a register model |
| NVIDIA MCP51 to MCP89 (nForce) | [nForce driver](nforce/mod.rs) | Start sequence of every chip, speed and duplex, remote management, frames in flight, errors, RX, TX and ring wrap against a register model |
| Marvell 88E8035 to 88E8075 (Yukon 2) | [Yukon driver](yukon/mod.rs) | Start sequence of every family, speed and duplex, errors, a receiver that stops, RX, TX and ring wrap against a register model |
| Realtek RTL8168, RTL8125, RTL8126 and RTL8127 | [Realtek driver](realtek/mod.rs) | Start sequence of every chip version against a register model, RX, TX and ring wrap in every descriptor format |

The C+ path requires revision 0x20 or later and uses the primary wired slot
when free. Older RTL8139 chips require a different receive engine. A guest
test with the unrelated Realtek 8029 checks that it remains unbound.
These checks do not establish physical PHY operation, transfer rates or
simultaneous multi-adapter support.

## Reproduce

Use a stopped private overlay made from the [shared baseline](../../docs/compat-vms.md)
with the kernel being tested. Each invocation starts a disposable snapshot
with a single NIC on a restricted user network.

```sh
for model in pcnet rtl8139 e1000e e1000 ne2k_pci; do
    python3 tests/drivers/pci_lan.py --model "$model" --disk "$DISK" \
        --log "build/$model.serial" >"build/$model.test" 2>&1 || exit 1
done
python3 tests/drivers/pci_lan.py --model pcnet --exercise --disk "$DISK" \
    --log build/pcnet-exercise.serial >build/pcnet-exercise.test 2>&1
rustc --edition 2021 --test tests/drivers/ethernet.rs -o build/ethernet-test
build/ethernet-test >build/ethernet-test.log 2>&1
rustc --edition 2021 --test tests/network/ethernet_dma.rs -o build/ethernet-dma-test
build/ethernet-dma-test >build/ethernet-dma-test.log 2>&1
```

The PCnet driver uses software style 2, word I/O and 64 RX and TX
descriptors with 32-bit physical addresses. It is built into the x86-64
kernel used by the installer and installed system. Only the PCI II chip
signature is accepted. The primary network worker polls the adapter.
There is no live PCI driver replacement path or external firmware.

The optional exercise uses a private socket pair in place of the user
network. A local DHCP and DNS peer checks the guest MAC, answers four
guest echo requests, then checks 256 variable-size echo replies byte for
byte after link recovery. This exercises repeated descriptor wrap in both
directions. Physical throughput and real card hotplug remain untested.

## USB Ethernet

[Remote NDIS 1.0](../usb/cdc_ecm/rndis.rs) uses class control requests and
bulk packet messages over the CDC Ethernet transport. It requires a Union
descriptor, a valid current MAC, media connected at probe and a directed,
multicast and broadcast filter. ECM or NCM remains preferred on dual-mode
xHCI devices. Reconnecting a directly attached adapter reinitializes the
USB function. Changing media state without unplugging, asynchronous status
updates, physical adapters and multi-NIC use still need validation.

The OHCI exercise uses the QEMU USB network device, reconnects it, waits
for a second DHCP lease and runs the same DNS and frame checks as PCI.
The USB redirection fixture separately covers composite class matching,
two incoming packets per transfer and detach on both controllers.

```sh
python3 tests/drivers/pci_lan.py --model rndis --exercise --disk "$DISK" \
    --log build/rndis.serial >build/rndis.test 2>&1
for hc in qemu-xhci pci-ohci; do
    python3 tests/drivers/ncm.py --rndis --controller "$hc" --disk "$DISK" \
        --log "build/rndis-$hc.serial" >"build/rndis-$hc.test" 2>&1 || exit 1
done
rustc --edition 2021 --test drivers/usb/cdc_ecm/rndis.rs -o build/rndis-host
build/rndis-host >build/rndis-host.log 2>&1
```

## ASIX AX88772

The native USB driver targets 0b95:7720 with the embedded PHY on xHCI and
OHCI. It powers the PHY, negotiates 10/100 Ethernet, configures the MAC
from the link partner's advertisement and checks carrier every 500 ms.
The USB worker drains a bounded queue so protocol callers do not wait on a
synchronous bulk transfer while holding the primary network lock. A lost
carrier discards queued transmits. The x86 kernel includes the driver in
both installer and installed system. No external firmware is needed.

The fixture supplies vendor controls, the PHY, bulk endpoints and a private
network peer. It checks startup, cable loss and reconnect on the same USB
device, renewed DHCP, DNS, four pings, 256 variable-size echoes and detach.
It includes odd-size alignment and two Ethernet frames per bulk transfer.
Physical adapters, external PHY variants, AX88772A/B and sustained throughput
are unverified. Run against a private guest disk as above.

```sh
rustc --edition 2021 --test drivers/usb/cdc_ecm/asix_frame.rs -o build/ax-frame-test
build/ax-frame-test >build/ax-frame-test.log 2>&1
for hc in qemu-xhci pci-ohci; do
    python3 tests/drivers/asix.py --controller "$hc" --disk "$DISK" \
        --log "build/ax-$hc.serial" >"build/ax-$hc.test" 2>&1 || exit 1
done
```

Add `--benchmark` to the xHCI AX88772 test to measure 4096 short echoes
(16 per receive aggregate). The fixture enters a command using a concurrent
USB keyboard. Its reported elapsed time includes the test harness key
delays and is a functional check, not a physical input latency estimate.
The USB worker sleeps at least one timer tick after every batch, briefly
polls active ASIX queues at 1 ms and returns to a 10 ms idle cadence.
Other class drivers and hotplug keep independent deadlines.

## ASIX AX88179

The AX88179 (0b95:1790) uses separate PHY control, MAC register access,
clock startup and frame formats. It shares the USB queue and carrier
polling with AX88772. RX aggregates are capped at one 4 KiB page and
validated before delivery. TX offload and jumbo frames are disabled.
A busy TX FIFO defers link-up to the next scheduled poll.

The USB redirection model checks PHY restart, link state and a busy FIFO,
then exercises DHCP before and after cable reconnect, DNS, echoes and
detach. xHCI uses High Speed and OHCI uses Full Speed. SuperSpeed and
physical device performance remain unverified. These are isolated driver
tests and do not establish Gigabit line rate.

```sh
rustc --edition 2021 --test drivers/usb/cdc_ecm/ax88179_frame.rs -o build/axge-frames
build/axge-frames >build/axge-frames.log 2>&1
python3 tests/drivers/asix.py --ax88179 --benchmark --disk "$DISK" \
    --log build/axge.serial >build/axge.test 2>&1
python3 tests/drivers/asix.py --ax88179 --controller pci-ohci --disk "$DISK" \
    --log build/axge-ohci.serial >build/axge-ohci.test 2>&1
```

## Microchip LAN95xx

The built-in USB Ethernet driver supports the integrated PHY protocol of
LAN9500 (0424:9500), LAN9500A (0424:9e00) and LAN951x (0424:ec00).
The driver checks the silicon ID and requires a valid device MAC. It
declines external PHY configurations and boards requiring a MAC supplied
by platform firmware. The driver needs no separate firmware download.

The driver bounds MAC reset, MDIO and PHY reset waits. It negotiates
10/100 Ethernet, configures duplex from the common capabilities and
rechecks carrier every 500 ms. A 4 KiB receive page holds aligned
aggregates with per-frame status and FCS. The decoder validates the
entire transfer before queueing frames and drops packets flagged by
the MAC. The transmit path sends one segment per frame.

The LAN9500 USB redirection model checks address restoration, PHY
configuration, a switch from 100 full-duplex to 10 half-duplex across
cable reconnect, DHCP renewal, DNS, ICMP and USB detach. The xHCI
benchmark adds short bursts and simultaneous keyboard input. Physical
adapters and hub variants still need hardware testing.

```sh
rustc --edition 2021 --test tests/drivers/smsc95xx.rs -o build/lan95xx-test
build/lan95xx-test >build/lan95xx-test.log 2>&1
python3 tests/drivers/asix.py --smsc95xx --benchmark --disk "$DISK" \
    --log build/lan95xx.serial >build/lan95xx.test 2>&1
python3 tests/drivers/asix.py --smsc95xx --controller pci-ohci --disk "$DISK" \
    --log build/lan95xx-ohci.serial >build/lan95xx-ohci.test 2>&1
```

## Variable-size Ethernet stress test

For the intermittent AX88772 OHCI timeout tracked in #1919, use the same
host and guest settings on both revisions. The default exercise sends 256
echo requests. The extended exercise sends 4096 in groups of eight with
the same four-second deadline per group, checks each reply byte for byte
and reports the missing sequence numbers on timeout. The optional
`--benchmark` adds a separate short-frame test after this exercise.

```sh
python3 tests/drivers/asix.py --controller pci-ohci --variable-count 4096 \
    --disk "$DISK" --log build/ax-ohci-long.serial >build/ax-ohci-long.test 2>&1
```
