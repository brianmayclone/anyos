#!/bin/bash
# Copyright (c) 2024-2026 Christian Moeller
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT

# Convert the UEFI disk image to VMDK for VirtualBox and VMware
# Usage: ./scripts/convert_vmdk.sh [--out path/to/anyos.vmdk]

set -euo pipefail

BUILD_DIR="$(cd "$(dirname "$0")/.." && pwd)/build"
IMAGE="$BUILD_DIR/anyos-uefi.img"
OUT="$BUILD_DIR/anyos.vmdk"

case "${1:-}" in
    --out) OUT="${2:?--out expects a path}" ;;
    --out=*) OUT="${1#--out=}" ;;
    '') ;;
    *) echo "Usage: $0 [--out path/to/anyos.vmdk]"; exit 1 ;;
esac
if [ ! -f "$IMAGE" ]; then
    echo "Disk image not found: $IMAGE. Run scripts/build.sh first." >&2
    exit 1
fi

qemu-img convert -p -f raw -O vmdk "$IMAGE" "$OUT"
echo "Done: $OUT"
echo "Add it as an existing hard disk to a 64-bit VM and set the firmware to EFI."
