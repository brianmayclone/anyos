# Intel VT-d DMA remapping on x86-64

The first anyOS consumer is the host E1000 Ethernet driver. Its DMA
addresses can refer to RAM above 4 GiB while the device uses 32-bit
addresses. AVM continues to use VT-x or AMD-V for CPU virtualization.
This driver does **not** assign a PCI device to an AVM guest.

## Selecting the mode

In the UEFI boot menu, select **6. anyOS (Intel VT-d for E1000)** for
one boot. Pressing **6** at the splash screen selects the same entry.
It sets `verbose vtd=e1000`. The default entry leaves the remapper alone.

The kernel checks the ACPI DMAR checksum, structure lengths, hardware
register address and requester scope. The log shows `[vt-d] active`
with PCI address, domain, page-table depth, mapped page count and IOVA
base only after the hardware acknowledges translation enable. The current
driver picks one Intel 82540EM or 82545EM. On an unsupported configuration
the requested driver stays offline and logs `[vt-d] E1000 refused`. Check
the serial log for the reason. Choose the normal entry on reboot to
restore the previous DMA behavior.

## DMA layout and lifetime

During early boot the driver clears and reads back the PCI bus-master
bit. The kernel builds a legacy root table, a bus-0 context table and
three or four levels of 4 KiB second-stage page tables. For noncoherent
page walks it flushes the table cache lines before publication. It sets
the root pointer, invalidates the context cache and IOTLB, checks the
completion status and enables translation. Waits are bounded. The driver
then programs the ring addresses before allowing bus mastering.

| IOVA start | Pages | Access from the selected NIC |
| --- | ---: | --- |
| `0x10000000` | 1 | RX descriptors, read and write |
| `0x10001000` | 256 | Received packets, write |
| `0x10101000` | 1 | TX descriptors, read and write |
| `0x10102000` | 256 | Outgoing packets, read |

Domain 2 maps only these 514 frames. CPUs access the frames via the
kernel physmap. The mappings stay pinned for the lifetime of the driver.
If acknowledgement fails after publication, keep the rings and tables
reserved and leave the device disabled. Returning those pages to the
allocator could permit stale DMA into another allocation.

Other enumerated boot devices in the same scope use pass-through
contexts in domain 1. This preserves existing disk and display drivers.
**Only the selected network controller has restricted DMA.** Firmware
may have used the NIC before kernel startup.

## Current limits

* Discovery uses the x86 ACPI RSDT. The implementation accepts one 4 KiB
  DRHD in segment 0 with include-all or explicit bus-0 endpoint scopes.
  IOAPIC and HPET scope records can coexist with those endpoints.
* The selected NIC must be a single-function endpoint directly on bus 0.
  PCI bridges, other buses, multiple remappers, RMRRs and additional DMAR
  structures are rejected. The kernel does not take over a remapper
  that is already active.
* Supported units provide legacy translation, a 39- or 48-bit adjusted
  guest address width, register-based invalidation and pass-through.
  Tables are immutable. There is no runtime detach or rebind, interrupt
  remapping, guest DMA mapping API, or support for untrusted passthrough.
* Tests use a QEMU Intel IOMMU. Physical Intel hardware remains untested.

The [Intel VT-d architecture specification, revision 5.0](https://cdrdv2-public.intel.com/831418/vt-directed-io-spec.pdf)
describes invalidation in chapter 6, DMAR in chapter 8, table formats
in chapter 9 and command registers in chapter 11.

## Reproducing the checks

Run from the repository root after building the UEFI image. The Rust
tests independently walk the generated tables, check page permissions
and exercise invalid DMAR and capability data.

```sh
mkdir -p build/diagnose/vtd
rustc --edition 2021 --test -O tests/intel_vtd.rs -o build/diagnose/vtd/host
build/diagnose/vtd/host >build/diagnose/vtd/host.log 2>&1
```

The boot tests require KVM, OVMF, Python 3 and QEMU with Intel IOMMU
and PCI tracing enabled. The trace parser was verified with QEMU 10.2.1.
Each test uses a disposable disk snapshot, a restricted user network
with local DHCP and no physical PCI devices. Override `--ovmf` or
`--qemu` when needed.

```sh
set -e
for mode in ordinary absent unsupported bridge high; do
    python3 tests/intel_vtd.py --"$mode" --output "build/diagnose/vtd/$mode" \
        >"build/diagnose/vtd/$mode.log" 2>&1
done
python3 tests/intel_vtd.py --width 39 --high --output build/diagnose/vtd/high39 \
    >build/diagnose/vtd/high39.log 2>&1
```

The `--high` tests put 512 MiB of a 1536 MiB guest above 4 GiB.
The checks require an actual DHCP ACK, AHCI startup and the login
screen. The QEMU trace must show the expected translation and direction
bits for both descriptor rings and packet traffic, with at least one
physical page above 4 GiB. Separate negative tests verify that PCI bus
mastering stays disabled if the DMAR table is absent, DMA translation
is unavailable, or a PCI bridge is present.
