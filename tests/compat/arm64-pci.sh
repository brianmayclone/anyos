#!/usr/bin/env bash
# Boot one disposable NVMe-backed ARM64 guest at a time. No build or guest network.
# Usage: tests/compat/arm64-pci.sh [kernel.elf [anyos.img]]
set -euo pipefail
export LC_ALL=C
repo=$(cd "$(dirname "$0")/../.." && pwd)
kernel=${1:-"$repo/build/arm64/kernel.elf"}
image=${2:-"$repo/build/arm64/anyos.img"}
if [[ $# -gt 2 || ! -r $kernel || ! -r $image ]]; then
    echo "Usage: $0 [kernel.elf [anyos.img]] (both must be readable)" >&2
    exit 2
fi

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
# virt wires INTA on slot N to GIC SPI 3 + (N mod 4).
slot=2
intid=$((32 + 3 + slot % 4))
for its in on off; do
    serial="$work/$its.serial"
    trace="$work/$its.trace"
    if [[ $its == on ]]; then
        route="[PCI] MSI-X via ITS device=$((slot * 8)) vector="
        iar=0x2000
    else
        route="[PCI] INTx INTID=$intid vector="
        printf -v iar '0x%x' "$intid"
    fi

    # Keep traces separate from UART output so interrupt callbacks cannot
    # split a serial message. snapshot=on redirects writes into a temporary overlay.
    rc=0
    timeout -k 2s 8s qemu-system-aarch64 \
        -machine "virt,gic-version=3,its=$its" -cpu max -smp 1 -m 512M \
        -display none -monitor none -serial "file:$serial" -nic none -no-reboot \
        -kernel "$kernel" \
        -drive "if=none,id=disk,file=$image,format=raw,snapshot=on" \
        -device "nvme,drive=disk,serial=anyOS-test,addr=$slot" \
        -trace gicv3_icc_iar1_read -trace pci_nvme_flush_ns 2>"$trace" || rc=$?

    # A running guest is stopped by timeout (124). Neither timeout nor exit
    # alone demonstrates boot, interrupt delivery or a namespace flush.
    if [[ $rc != 124 && $rc != 0 ]] ||
       ! grep -aFq "$route" "$serial" ||
       ! grep -aFq 'NVMe: disk 0:' "$serial" ||
       ! grep -aFq "Mounted exFAT at '/'" "$serial" ||
       ! grep -aEq "^gicv3_icc_iar1_read .*value $iar$" "$trace" ||
       ! grep -aEq '^pci_nvme_flush_ns nsid 0x1$' "$trace" ||
       grep -aiqE 'kernel panic|panicked at' "$serial"; then
        echo "FAIL its=$its exit=$rc expected $route and ICC_IAR1=$iar" >&2
        tail -n 50 "$serial" >&2 || true
        tail -n 12 "$trace" >&2
        exit 1
    fi
    echo "PASS its=$its slot=$slot ICC_IAR1=$iar exFAT root and NVMe namespace flush"
done

# Place blkdebug above a disposable raw copy. A snapshot above blkdebug
# would receive the requests instead of the fault injector.
cp --reflink=auto --sparse=always -- "$image" "$work/disk.img"
serial="$work/error.serial"
rc=0
timeout -k 2s 8s qemu-system-aarch64 \
    -machine virt,gic-version=3,its=on -cpu max -smp 1 -m 512M \
    -display none -monitor none -serial "file:$serial" -nic none -no-reboot \
    -kernel "$kernel" \
    -blockdev "driver=file,node-name=under,filename=$work/disk.img" \
    -blockdev driver=blkdebug,node-name=fail,image=under,inject-error.0.event=none,inject-error.0.iotype=flush,inject-error.0.errno=5 \
    -device "nvme,drive=fail,serial=anyOS-test,addr=$slot" || rc=$?
if [[ $rc != 124 && $rc != 0 ]] ||
   ! grep -aFq 'NVMe: I/O error' "$serial" ||
   ! grep -aFq '[storage] flush failed on disk=0' "$serial" ||
   grep -aiqE 'kernel panic|panicked at' "$serial"; then
    echo "FAIL injected error did not propagate through NVMe and block storage" >&2
    tail -n 50 "$serial" >&2 || true
    exit 1
fi
echo 'PASS injected Flush error propagated to block storage'
