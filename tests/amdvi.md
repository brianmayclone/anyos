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
version deliberately has no automatic takeover or support for shared units.
No existing IOMMU configuration is overwritten. GPU boot still needs an
independent display owner, power and firmware sequence and native queues.

1. Call `Controller::take(boot, scope)` once. Disable bus mastering on the
   owned endpoint and confirm DMA is idle before calling
   `claim(&device, bytes, address_bits, alignment)`. The fixed base is 1 GiB.
   The maximum reservation is 1 GiB. Keep GPU virtual addresses separate.
2. Keep each CPU physical run pinned. Call
   `map_at(phys, domain.base() + offset, bytes, writable)` for each run.
   Leave gaps unmapped. No writable aliases of read-only pages are permitted
   by the owner. The provider owns its control pages, the driver owns its pins.
3. Call `commit()` before enabling mastering. Publication installs the DTE,
   invalidates the device and domain translations, then waits for a unique
   completion write. Other requesters retain ordinary untranslated DMA.
4. Poll `faulted()` before accepting device completions. Call `quarantine()`
   on a device timeout. Stop the device and disable mastering before
   `retire()`. Only a successful retirement releases the driver's obligation
   to retain published payload pins. An ambiguous timeout or fault requires
   holding them through reset. Control pages stay live until platform reset.

## Tests

Run `rustc --edition 2021 --test tests/amdvi.rs -o build/amdvi-test` and
`build/amdvi-test`. Optionally set `TEST_AMD_IVRS` to a private IVRS file
and `TEST_AMD_IDS` to comma-separated hexadecimal requester IDs.

For the hardware interface tests build disposable UEFI images with one extra
kernel Cargo feature per run. Use QEMU 10.2 with standard VGA, Q35, no host
devices or passthrough, and the following additional options.

```
-machine q35
-device amd-iommu,intremap=off,pt=off,dma-remap=on
-device edu,dma_mask=0xffffffff
```

* `amdvi-guest-test` maps a read-only source and writable destination in
  a 512 MiB domain and checks the round trip, followed by retirement.
* `amdvi-fault-test` performs the same transfer followed by a write to an
  unmapped page. It requires a latched event and refused retirement.

Require the serial markers `translated DMA round trip passed`, either
`retirement passed` or `fault quarantine passed`, and `guest test Ok(())`.
Both boots must continue to the desktop. To verify the negative control,
turn off `dma-remap` in a disposable guest. The completion commands still
work, but the payload check must fail. Never use these test kernels on
physical machines. The guest tests verify the DMA controller interface,
not execution on a physical GPU.
