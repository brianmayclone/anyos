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
def user32 RegisterClassExA@4 CreateWindowExA@48 DestroyWindow@4 GetDC@4 ReleaseDC@8 DrawTextA@20 DrawTextW@20
def gdi32 TextOutA@20 TextOutW@20 GdiFlush@0 GetTextExtentPoint32W@16 GetGlyphIndicesW@20 \
    GetCharABCWidthsFloatA@16 GetCharABCWidthsFloatW@16 GetCharABCWidthsA@16 GetCharABCWidthsW@16 GetCharWidthI@20 \
    CreateFontW@56 SelectObject@8 GetTextMetricsW@8 DeleteObject@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_gditext32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
