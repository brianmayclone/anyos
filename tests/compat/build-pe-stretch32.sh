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
def user32 GetDC@4 ReleaseDC@8 FillRect@12
def gdi32 CreateDCA@16 CreateDCW@16 GetDeviceCaps@8 CreateCompatibleDC@4 CreateCompatibleBitmap@12 \
    DeleteDC@4 SelectObject@8 DeleteObject@4 CreateSolidBrush@4 GetPixel@12 \
    GetStretchBltMode@4 SetStretchBltMode@8 StretchBlt@44
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_stretch32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
