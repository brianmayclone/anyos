# ARM64 firmware boot on QEMU virt

Use the local nightly Rust toolchain with rust-src, the cached dependencies
of bootloader/uefi/Cargo.lock, a C compiler, QEMU and AAVMF. The EFI build
runs offline. Set AAVMF_DIR if the firmware lives outside /usr/share/AAVMF.
Start with build/arm64/kernel.elf and the GPT disk from build-image.sh.

```sh
bash scripts/arm64/build-uefi-image.sh build/arm64/kernel.elf build/arm64/anyos.img build/arm64/anyos-uefi.img
bash tests/compat/arm64-uefi.sh
bash tests/compat/arm64-acpi.sh
rustc --edition 2021 --test kernel/src/arch/arm64/acpi/tables/tests.rs -o build/arm64/acpi-tests
build/arm64/acpi-tests
```

The image builder keeps the exFAT volume at LBA 2048 in a copy of the
source disk and appends a 32 MiB FAT16 EFI System Partition. To stage the
files alone, run the following command.

```sh
bash scripts/arm64/build-uefi.sh build/arm64/kernel.elf build/arm64/esp/EFI/BOOT/BOOTAA64.EFI
```

AAVMF loads EFI/BOOT/BOOTAA64.EFI from NVMe. The shared anyOS Rust loader
selects a GOP mode, shows the menu and reads System/kernel.bin from that ESP.
The ARM64 file is a physical-load ELF. The loader checks its machine, entry
point, file bounds and segment layout before copying it into reserved RAM.

The four-CPU test boots through graphical login and then corrupts the ELF
in a disposable image to verify rejection before handoff. The two-CPU ACPI
test uses a separate temporary ESP, exercises GOP without VirtIO graphics,
and checks interrupt delivery, SMMUv3 and the missing-ACPI case.

For an interactive boot with temporary disk writes, use the following command.

```sh
qemu-system-aarch64 -machine virt,gic-version=3,its=on,acpi=on \
  -cpu cortex-a72 -smp 4 -m 512M -bios "${AAVMF_DIR:-/usr/share/AAVMF}/AAVMF_CODE.fd" \
  -device ramfb -device virtio-keyboard-device -device virtio-mouse-device \
  -drive if=none,id=os,file=build/arm64/anyos-uefi.img,format=raw,snapshot=on \
  -device nvme,drive=os,serial=anyOS-uefi,addr=2,bootindex=1 -nic none -serial stdio
```

With QEMU 10.2.1 and AAVMF 2025.11, a diskless control with CPU model max
reproduced an EL1 instruction abort at 0x18eac immediately after a TCR_EL1
write, before anyOS ran. Cortex-A72 reached the boot manager in the same
control. The control does not distinguish a QEMU defect from a firmware defect.

## Handoff

Direct ELF boot uses the device tree. EFI boot passes the shared BootInfo
layout at 0x403ff000 in x0. It contains the RSDP, GOP geometry and address,
boot parameters, kernel extent and a pointer to the E820 array at 0x403f9000.
After ExitBootServices the loader sorts the map and cleans the cache before
entering boot.S, which handles EL2 and installs the kernel page tables.
The allocator reserves the low pages through the kernel. Its usable memory
ends before the first gap, framebuffer or outstanding reservation. The ACPI
reader accepts only advertised reclaim and NVS ranges in mapped RAM.

Both paths populate the same hardware description. The shared ACPI reader
checks the root and SDT checksums. ARM64 requires an XSDT with one MADT,
GTDT, SPCR, FADT, IORT and MCFG each. Invalid required tables stop boot.
The GICv3, PL011 and PCI windows follow the QEMU virt map. The ACPI path
uses segment zero with high ECAM, fixed virt BAR apertures and interrupt
swizzling. Generic AML resource discovery and other boards remain untested.
IORT supplies the ITS mapping and DMA coherence. Detecting SMMUv3 disables
PCI DMA across the entire host, including partially translated domains.
