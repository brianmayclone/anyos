#!/usr/bin/env bash
# Exercise firmware discovery without -kernel or a supplied device tree.
# Usage: tests/compat/arm64-acpi.sh [kernel.elf [anyos.img]]
set -euo pipefail
export LC_ALL=C
repo=$(cd "$(dirname "$0")/../.." && pwd)
kernel=${1:-"$repo/build/arm64/kernel.elf"}
image=${2:-"$repo/build/arm64/anyos.img"}
firmware=${AAVMF_DIR:-/usr/share/AAVMF}
if (( $# > 2 )); then
    echo "Usage: $0 [kernel.elf [anyos.img]]" >&2
    exit 2
fi
for file in "$kernel" "$image" "$firmware/AAVMF_CODE.fd"; do
    if [[ ! -r $file ]]; then
        echo "Missing file: $file" >&2
        exit 2
    fi
done

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
bash "$repo/scripts/arm64/build-uefi.sh" "$kernel" "$work/esp/EFI/BOOT/BOOTAA64.EFI"

fail() {
    echo "FAIL $mode: $1" >&2
    tail -n 60 "$log" >&2
    tail -n 8 "$trace" >&2
    exit 1
}

require() {
    grep -aEq "$1" "$log" || fail "missing $1"
}

reject() {
    if grep -aEq "$1" "$log"; then fail "unexpected $1"; fi
}

for mode in direct smmuv3 no-acpi; do
    case "$mode" in
        direct) extra=acpi=on ;;
        smmuv3) extra=acpi=on,iommu=smmuv3 ;;
        no-acpi) extra=acpi=off ;;
    esac
    log="$work/$mode.serial"
    trace="$work/$mode.trace"
    # Keep both the EFI loader and /System/kernel.bin on the temporary ESP.
    # The root filesystem must come from the separate NVMe snapshot.
    cp -R "$work/esp" "$work/$mode"
    rc=0
    timeout -k 2s 16s qemu-system-aarch64 \
        -machine "virt,gic-version=3,its=on,$extra" -smp 2 -cpu cortex-a72 -m 512M \
        -display none -nic none -monitor none -no-reboot -serial "file:$log" \
        -bios "$firmware/AAVMF_CODE.fd" -device ramfb \
        -drive "if=none,id=esp,format=raw,file=fat:rw:$work/$mode" \
        -device virtio-blk-pci,drive=esp,bootindex=1,addr=1 \
        -drive "if=none,id=disk,format=raw,snapshot=on,file=$image" \
        -device nvme,drive=disk,serial=anyOS-acpi,addr=2 \
        -trace gicv3_icc_iar1_read 2>"$trace" || rc=$?
    [[ $rc == 124 || $rc == 0 ]] || fail "QEMU exit $rc"
    reject 'kernel panic|Kernel panic|panicked at|DTB @ 0x0*[1-9a-fA-F]'
    if [[ $mode == no-acpi ]]; then
        require 'anyOS EFI: missing ACPI'
        reject 'anyOS Kernel \(arm64\)|ACPI XSDT validated|Mounted exFAT'
        echo "PASS AAVMF refused boot without ACPI"
        continue
    fi
    require '\[UEFI\] Jumping to kernel\.\.\.'
    require '\[ARM64\] UEFI BootInfo: E820='
    require '\[ARM64\] ACPI XSDT validated'
    require '\[OK\] SMP: 2 CPUs online'
    require 'PCI 00:02\.0 .*class=01:08'
    if [[ $mode == smmuv3 ]]; then
        require '\[ARM64\] SMMU detected, PCI DMA disabled'
        require '\[PCI\] ECAM .*direct=false'
        require '\[ARM64\] No block device detected'
        reject 'NVMe: disk |MSI-X via ITS|Mounted exFAT'
        echo "PASS ACPI SMMUv3 detected, NVMe DMA disabled"
    else
        require '\[PCI\] ECAM .*direct=true'
        require '\[PCI\] MSI-X via ITS device=16 vector='
        require 'NVMe: disk 0: [0-9]+ queues, (one MSI-X interrupt|an interrupt each)'
        require "Mounted exFAT at '/' .*device 0\)"
        grep -aEq '^gicv3_icc_iar1_read .*value 0x2000$' "$trace" || fail 'missing LPI 8192'
        echo "PASS AAVMF ACPI, SMP2, PCI NVMe MSI-X LPI 8192 and exFAT root"
    fi
done
