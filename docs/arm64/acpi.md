# ARM64 firmware boot on QEMU virt

Build the ARM64 kernel and provide a raw anyOS boot image. From the repository
root, run the following checks with the local Rust compiler, Clang, LLD,
QEMU and AAVMF. Set AAVMF_DIR if the firmware lives outside /usr/share/AAVMF.

```sh
bash scripts/arm64/build-uefi.sh build/arm64/kernel.elf build/arm64/BOOTAA64.EFI
bash tests/compat/arm64-acpi.sh build/arm64/kernel.elf build/arm64/anyos.img
rustc --edition 2021 --test kernel/src/arch/arm64/acpi/tables/tests.rs -o build/arm64/acpi-tests
build/arm64/acpi-tests
```

The smoke test builds its own EFI application in a temporary directory.
AAVMF loads it from a disposable FAT volume. The application embeds the
kernel's physical ELF segments. A separate NVMe snapshot provides the root
filesystem. The test uses Cortex-A72, two CPUs, GICv3 with ITS and 512 MiB.
On this host the AAVMF run with CPU model max stalled before the EFI entry.

## Handoff

Direct ELF boot uses the device tree. EFI boot reserves the page at
0x403ff000 and passes its address in x0 after ExitBootServices. Its first
four little-endian 64-bit words are the magic 0x41435049414e594f, the
exclusive end of usable RAM, the ACPI 2 RSDP address and the number of
ACPI memory ranges. Each following pair is a physical start and exclusive
end. The allocator reserves the low pages through the kernel. Its usable
memory ends before the first gap or outstanding reservation. The ACPI
reader accepts only advertised reclaim and NVS ranges in mapped RAM.

Both paths populate the same hardware description. The shared ACPI reader
checks the root and SDT checksums. ARM64 requires an XSDT with one MADT,
GTDT, SPCR, FADT, IORT and MCFG each. Invalid required tables stop boot.
The GICv3, PL011 and PCI windows follow the QEMU virt map. The ACPI path
uses segment zero with high ECAM, fixed virt BAR apertures and interrupt
swizzling. Generic AML resource discovery and other boards remain untested.
IORT supplies the ITS mapping and DMA coherence. Detecting SMMUv3 disables
PCI DMA across the entire host, including partially translated domains.
