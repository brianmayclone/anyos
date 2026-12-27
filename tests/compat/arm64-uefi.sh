#!/usr/bin/env bash
# Boot a disposable GPT disk via AAVMF, then corrupt its ESP payload and
# verify that the loader stops before kernel entry. No -kernel or -dtb.
# Usage: tests/compat/arm64-uefi.sh [kernel.elf [anyos.img]]
set -euo pipefail
export LC_ALL=C
repo=$(cd "$(dirname "$0")/../.." && pwd)
kernel=${1:-"$repo/build/arm64/kernel.elf"}
image=${2:-"$repo/build/arm64/anyos.img"}
code=${AAVMF_DIR:-/usr/share/AAVMF}/AAVMF_CODE.fd
if (( $# > 2 )); then
    echo "Usage: $0 [kernel.elf [anyos.img]]" >&2
    exit 2
fi
for file in "$kernel" "$image" "$code"; do
    [[ -r $file ]] || { echo "Missing file: $file" >&2; exit 2; }
done
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
disk="$work/gpt.img"
bash "$repo/scripts/arm64/build-uefi-image.sh" "$kernel" "$image" "$disk"

fail() {
    echo "FAIL $mode: $1" >&2
    tail -n 55 "$log" >&2
    exit 1
}

require() {
    grep -aFq "$1" "$log" || fail "missing $1"
}

for mode in normal broken; do
    if [[ $mode == broken ]]; then
        # The image builder appends a fresh FAT16 ESP after the original disk.
        # Locate the complete contiguous ELF there, never in the root volume.
        python3 - "$kernel" "$image" "$disk" <<'PY'
import mmap
from pathlib import Path
import sys

kernel, source, copy = map(Path, sys.argv[1:])
elf = kernel.read_bytes()
with copy.open("r+b") as f, mmap.mmap(f.fileno(), 0) as disk:
    start = disk.find(elf, source.stat().st_size)
    if not elf.startswith(b"\x7fELF") or start < 0 or disk.find(elf, start + 1) != -1:
        sys.exit("expected one intact kernel.bin in the appended ESP")
    disk[start] = 0
PY
    fi
    log="$work/$mode.serial"
    rc=0
    limit=35
    [[ $mode != broken ]] || limit=16
    # AAVMF 2025.11 on QEMU 10.2.1 stalls in firmware with -cpu max,
    # even with no disk attached. cortex-a72 reaches the boot manager.
    timeout -k 2s "$limit" qemu-system-aarch64 \
        -machine virt,gic-version=3,its=on,acpi=on -cpu cortex-a72 \
        -accel tcg,thread=single -smp 4 -m 512M -bios "$code" \
        -display none -monitor none -nic none -serial "file:$log" -no-reboot \
        -device ramfb -device virtio-gpu-device \
        -device virtio-keyboard-device -device virtio-mouse-device \
        -drive "if=none,id=os,file=$disk,format=raw,snapshot=on" \
        -device nvme,drive=os,serial=anyOS-uefi,addr=2,bootindex=1 || rc=$?
    [[ $rc == 124 || $rc == 0 ]] || fail "QEMU exit $rc"
    if grep -aiEq 'kernel panic|panicked at|DTB @ 0x0*[1-9a-f]' "$log"; then
        fail "unexpected panic or device tree"
    fi
    if [[ $mode == broken ]]; then
        require '[UEFI] Invalid ARM64 kernel ELF'
        if grep -aEq 'Jumping to kernel|anyOS Kernel \(arm64\)|login: ui ready' "$log"; then
            fail "invalid ELF reached kernel handoff"
        fi
        echo 'PASS damaged kernel.bin rejected before handoff'
    else
        require '[UEFI] Framebuffer: '
        require '[ARM64] UEFI BootInfo: E820='
        require '[UEFI] Jumping to kernel...'
        require '[ARM64] ACPI XSDT validated'
        require '[OK] SMP: 4 CPUs online'
        require '[PCI] MSI-X via ITS device=16'
        require 'NVMe: disk 0:'
        require 'type=GptEsp'
        require "Mounted exFAT at '/'"
        require '[OK] Userspace compositor spawned'
        require 'login: ui ready'
        echo 'PASS AAVMF on NVMe GPT, ACPI SMP4, exFAT, compositor and login'
    fi
done
