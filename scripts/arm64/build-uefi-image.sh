#!/usr/bin/env bash
# Append a FAT16 ESP to a copy of build-image.sh's GPT disk. The exFAT
# partition stays at its original LBA and is never reformatted or mounted.
set -euo pipefail
if [[ $# != 3 || $3 -ef $1 || $3 -ef $2 || -d $3 ]]; then
    echo "Usage: $0 kernel.elf anyos.img output.img" >&2
    exit 2
fi
src=$(cd "$(dirname "$0")" && pwd)
mkimage="$src/../../buildsystem/mkimage/src"
mkdir -p "$(dirname "$3")"
work=$(mktemp -d "$(dirname "$3")/uefi-image.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
efi="$work/esp/EFI/BOOT/BOOTAA64.EFI"
bash "$src/build-uefi.sh" "$1" "$efi"
# Reuse mkimage's GPT and FAT writer without linking its x86 image builders.
cc=${CC:-cc}
"$cc" -O2 -ffunction-sections -Dmain=mkimage_main -c "$mkimage/mkimage.c" -o "$work/util.o"
"$cc" -O2 -Wl,--gc-sections -I"$mkimage" "$src/uefi/image.c" \
    "$mkimage/fat16.c" "$mkimage/gpt.c" "$work/util.o" -o "$work/append-esp"
cp --reflink=auto --sparse=always -- "$2" "$work/disk.img"
"$work/append-esp" "$work/disk.img" "$efi" "$work/esp/System/kernel.bin"
mv -f -- "$work/disk.img" "$3"
echo "Built $3 with exFAT root and ARM64 EFI System Partition"
