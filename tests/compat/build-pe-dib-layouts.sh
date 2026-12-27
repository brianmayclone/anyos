#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-dib-layouts.sh DIRECTORY: diblayouts32.exe and diblayouts64.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4'
    [user32]='GetDC@4 ReleaseDC@8 FillRect@12'
    [gdi32]='CreateCompatibleDC@4 CreateCompatibleBitmap@12 CreateDIBSection@24 SelectObject@8 DeleteObject@4 DeleteDC@4
        BitBlt@36 GetPixel@12 SetPixel@16 CreateSolidBrush@4 GetObjectW@12 SetBkColor@8 ExtTextOutW@32 GdiFlush@0'
    [gdiplus]='GdiplusStartup@12 GdipCreateFromHDC@8 GdipCreateSolidFill@8 GdipFillRectangleI@24 GdipDeleteGraphics@4
        GdipDeleteBrush@4'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86; else machine=i386:x86-64 target=x86_64 link=x64; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_dib_layouts.c" -o "$tmp/main.obj"
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/diblayouts$bits.exe" \
        "$tmp/main.obj" "$tmp"/*.lib
done
