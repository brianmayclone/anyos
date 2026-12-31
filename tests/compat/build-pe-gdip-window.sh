#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-gdip-window.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4)
user32=(CreateWindowExW:48 DestroyWindow:4 GetDC:4 ReleaseDC:8)
gdi32=(GetDeviceCaps:8 GetPaletteEntries:16 DeleteObject:4 SetPixel:16 SetTextColor:8 GetTextColor:4)
gdiplus=(GdiplusStartup:12 GdipCreateFromHWND:8 GdipCreateFromHWNDICM:8 GdipCreateFromHDC:8 GdipDeleteGraphics:4 GdipGetDpiX:8 GdipGetDpiY:8 GdipCreateSolidFill:8 GdipFillRectangleI:24 GdipCreateHalftonePalette:0 GdipGetDC:8 GdipReleaseDC:8 GdipCreateBitmapFromScan0:24 GdipGetImageGraphicsContext:8 GdipDisposeImage:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32 gdi32 gdiplus; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_gdip_window.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib" "$work/gdiplus.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-gdipwindow64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-gdipwindow32.exe}"
