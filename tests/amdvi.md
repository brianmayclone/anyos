# AMD-Vi PCI DMA domain

Ordinary kernels parse ACPI IVRS without programming the remapper. A single
segment-zero IVHD unit can provide one immutable 4 KiB-page domain. Multiple
IVHD versions must agree. Reserved-memory descriptors, ambiguous aliases
and unknown entries prevent ownership. IVRS scope alone cannot prove PCIe
group isolation or permission to replace firmware state.

## Owner contract

The platform owner must first drain **all** bus masters on the controller
and verify the firmware handoff, PCIe isolation, coherent unencrypted RAM,
absence of ATS and ordinary identity DMA for other devices. The first
version allows independent identity DMA after the initial takeover and
one translated requester per controller.
No existing IOMMU configuration is overwritten. GPU boot still needs an
independent display owner, power and firmware sequence and native queues.

1. Call `Controller::take(boot, scope)` once. Disable bus mastering on the
   owned endpoint and confirm DMA is idle before calling
   `claim(&device, bytes, address_bits, alignment)`. The fixed base is 1 GiB.
   The maximum reservation is 1 GiB. Keep GPU virtual addresses separate.
2. Call `block_peers(mask)` for inseparable multifunction peers. Call
   `handoff()` before starting unrelated drivers. It enables the controller
   with the target and its group blocked, invalidates the device table
   entries and waits for completion. Storage can then load the firmware.
3. Keep each CPU physical run pinned. Call
   `map_at(phys, domain.base() + offset, bytes, writable)` for each run.
   Leave gaps unmapped. No writable aliases of read-only pages are permitted
   by the owner. The provider owns its control pages, the driver owns its pins.
4. Call `commit()` before enabling mastering. Publication installs the DTE,
   invalidates the device and domain translations, then waits for a unique
   completion write. Other requesters retain ordinary untranslated DMA.
5. Poll `faulted()` before accepting device completions. Call `quarantine()`
   on a device timeout. Stop the device and disable mastering before
   `retire()`. Only a successful retirement releases the driver's obligation
   to retain published payload pins. An ambiguous timeout or fault requires
   holding them through reset. Control pages stay live until platform reset.

## Firmware handoff checks

For `gpu=amd` and `gpu=nvidia`, the UEFI loader enumerates up to 192
segment-zero PCI functions through EFI_PCI_IO_PROTOCOL. It calls Flush,
reads the Command register and PCIe Transactions Pending status, and
records the PCI address, identity, class and revision. It never writes
configuration space or disconnects a firmware driver. Only a successful
ExitBootServices seals the inventory at offset 256 of the existing boot
page. Tag 0xd2 preserves the preceding installed-memory field. The checksum
detects accidental corruption. It carries no authorization.

Before PCI drivers bind, anyOS compares the entire inventory and GOP owner
against its independent PCI scan. A missing record, changed requester,
unsuccessful firmware flush, enabled endpoint bus mastering or pending
transaction at either sample prevents GPU admission. A bridge's forwarding
bit alone does not count as an active endpoint. A complete inventory also
allows a read-only check of the matching AMD-Vi registers. The kernel
repeats the inventory checks inside `Lease::take`. Platform ownership,
including exclusion of firmware and SMM access, remains mandatory.

Run `rustc --edition 2021 --test tests/pci_handoff.rs -o build/pci-handoff`
and `build/pci-handoff`. For Q35 with AMD-Vi and the standard VGA, add
`--pci-handoff armed` to `tests/graphics/gpu_boot.py --mode amd` or
`--mode nvidia` on firmware that leaves endpoint DMA enabled. With an
older loader, use `--pci-handoff absent`. For a normal boot, use
`--mode normal --pci-handoff off`. Standard VGA must reach the desktop
without claiming a GPU engine. The EDU tests below use a separate virtual
test device with test-only ownership. They do not authorize a physical GPU.

### Coordinated device stop

After firmware release, a platform owner can pass the complete ordered set
of owned endpoint functions in one PCI slot to `amdvi::stop::group`. The
helper validates each identity before changing state. Each owner must stop
submissions and drain its own engines. Once every owner confirms idle,
the helper clears bus mastering, reads back PCI Command and waits for
pending PCIe transactions with a caller-provided deadline. Keep the owners
borrowed through handoff and call `Stopped::verify` on both sides. A failed
stop leaves the group reserved. Keep all DMA pins and never automatically
restart partially stopped functions.

The EDU guest checks both DMA engines before their first submission and
exercises this sequence with two functions. Physical GPU engine shutdown,
sibling ownership and firmware release still require platform-specific
integration. The ordinary boot path only observes devices.

## Physical GPU admission

The [GPU lease](../kernel/src/drivers/gpu/video/handoff.rs) matches the
selected primary GOP device, revision, segment-zero IVRS scope, MCFG and
a direct PCIe root port. The root must provide source validation and
peer request/completion redirection. The path rejects pre-existing ATS,
PRI, PASID, active virtual functions and pending endpoint transactions.
Devices without adequate endpoint isolation keep all inseparable functions
blocked. For example, a GPU and its HDMI audio function may share a group.
An audio driver cannot use that peer during this lease.

Only a platform owner that already drained DMA may call `Lease::take`
after PCI scan and before starting other drivers. Hand the resulting
non-copyable lease to GC 10.3.6 or GB202 after firmware preparation.
The drivers recheck the selected requester and path, map only owned pages
and enable PCI bus mastering after the completion fence. For an explicitly
selected GPU the existing boot probe performs read-only admission checks.
It cannot prove firmware release or take ownership on its own.

## Tests

Run `rustc --edition 2021 --test tests/amdvi.rs -o build/amdvi-test` and
`build/amdvi-test`. Optionally set `TEST_AMD_IVRS` to a private IVRS file
and `TEST_AMD_IDS` to comma-separated hexadecimal requester IDs.

Compile `tests/amdvi_isolation.rs` with the same rustc options for PCIe
capability-chain, active translation, multifunction and ECAM tests. The
optional private fixture uses `TEST_AMDVI_PCI` with four 4 KiB files named
`00:01.1`, `00:08.1`, `01:00.0` and `0c:00.0` for two root ports and GPUs.
It never changes hardware.

For the hardware interface tests build disposable UEFI images with one extra
kernel Cargo feature per run. Use QEMU 10.2 with standard VGA, Q35, no host
devices or passthrough, and the following additional options.

```
-machine q35
-device amd-iommu,intremap=off,pt=off,dma-remap=on
-device edu,dma_mask=0xffffffff,addr=03.0,multifunction=on
-device edu,dma_mask=0xffffffff,addr=03.1
```

* `amdvi-guest-test` maps a read-only source and writable destination in
  a 512 MiB domain and checks the round trip, followed by retirement.
* `amdvi-fault-test` performs the same transfer followed by a write to an
  unmapped page. It requires a latched event and refused retirement.
  A second EDU function attempts to overwrite a test-owned page. Its
  device entry must block the transfer and preserve the original marker.

Require the serial markers `blocked controller handoff passed`,
`translated DMA round trip passed`, either
`retirement passed` or `fault quarantine passed`, and `guest test Ok(())`.
Both boots must continue to the desktop. To verify the negative control,
turn off `dma-remap` in a disposable guest. The completion commands still
work, but the payload check must fail. Never use these test kernels on
physical machines. The guest tests verify the DMA controller interface,
not execution on a physical GPU.
