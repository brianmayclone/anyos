#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess@4
def user32 FillRect@12
def gdi32 CreateCompatibleDC@4 CreateBitmap@20 CreatePatternBrush@4 PatBlt@24 GetPixel@12 \
    SelectObject@8 DeleteObject@4 DeleteDC@4 SaveDC@4 RestoreDC@8 \
    SetTextColor@8 SetBkColor@8 SetBrushOrgEx@16 GetBrushOrgEx@8 GetObjectW@12
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_pattern32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
