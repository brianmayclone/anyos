#!/bin/sh
# Starts anyOS for ARM64 in a window of QEMU.
# start-linux.sh [memory in MiB]
set -eu
cd "$(dirname "$0")"
memory=${1:-2048}
command -v qemu-system-aarch64 >/dev/null || { echo "Install QEMU for ARM first, see README.md" >&2; exit 1; }
[ -f anyos-arm64.img ] || { echo "anyos-arm64.img has to be in this folder" >&2; exit 1; }
firmware=${FIRMWARE:-}
for file in /usr/share/qemu/edk2-aarch64-code.fd /usr/share/qemu-efi-aarch64/QEMU_EFI.fd \
    /usr/share/AAVMF/AAVMF_CODE.fd /usr/share/edk2/aarch64/QEMU_EFI.fd; do
    [ -n "$firmware" ] || [ ! -f "$file" ] || firmware=$file
done
[ -n "$firmware" ] || { echo "No ARM64 firmware found. Set FIRMWARE to its file." >&2; exit 1; }
# An ARM64 computer runs it itself, every other one has to translate.
if [ "$(uname -m)" = aarch64 ] && [ -w /dev/kvm ]; then
    how="-accel kvm -cpu host"
else
    how="-accel tcg,thread=multi -cpu max"
    echo "No hardware help on this computer: anyOS runs, but slowly."
fi
# shellcheck disable=SC2086
exec qemu-system-aarch64 -name "anyOS ARM64 alpha" -machine virt,gic-version=3 $how -smp 4 -m "$memory" \
    -bios "$firmware" -device ramfb -device virtio-gpu-device \
    -device virtio-keyboard-device -device virtio-mouse-device -nic none \
    -drive if=none,id=os,file=anyos-arm64.img,format=raw -device nvme,drive=os,serial=anyos,addr=2,bootindex=1 \
    -serial file:anyos-arm64.log
