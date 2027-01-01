#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-region-shapes.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
def() { printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$tmp/$1.def"; }
def KERNEL32 ExitProcess@4
def GDI32 CreateCompatibleDC@4 CreateDIBSection@24 SelectObject@8 CreateSolidBrush@4 DeleteObject@4 GetRgnBox@8 \
    PtInRegion@12 CreateRectRgn@16 CreatePolygonRgn@12 CreateRoundRectRgn@24 CreateEllipticRgn@16 FillRgn@12 \
    FrameRgn@20 ExtSelectClipRgn@12 GetClipBox@8 GetTextCharsetInfo@12
def USER32 CreateWindowExW@48 ValidateRect@8 InvalidateRgn@12 GetUpdateRect@12
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in KERNEL32 GDI32 USER32; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_region_shapes.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp"/*.lib
done
