#!/bin/bash
# Build the QEMU virt/AAVMF boot application with the anyOS kernel inside.
set -euo pipefail
if [ "$#" != 2 ]; then
    echo "Usage: $0 kernel.elf BOOTAA64.EFI" >&2
    exit 2
fi
src=$(cd "$(dirname "$0")/uefi" && pwd)
mkdir -p "$(dirname "$2")"
tmp=$(mktemp -d "$(dirname "$2")/uefi.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
export TMPDIR=$(realpath "$tmp")
python3 "$src/kernel.py" "$1" "$tmp"
cc=(clang --target=aarch64-pc-windows-msvc -ffreestanding -fno-stack-protector
    -fno-builtin -mgeneral-regs-only -Wall -Wextra -Werror -Os -c)
"${cc[@]}" "$src/boot.c" -I"$tmp" -o "$tmp/boot.obj"
(cd "$tmp" && "${cc[@]}" "$src/jump.S" -o jump.obj)
lld-link /subsystem:efi_application /entry:efi_main /nodefaultlib /machine:arm64 \
    /timestamp:0 /threads:2 /out:"$tmp/boot.efi" "$tmp/boot.obj" "$tmp/jump.obj"
mv "$tmp/boot.efi" "$2"
