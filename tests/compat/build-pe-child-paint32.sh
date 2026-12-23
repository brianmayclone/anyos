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
def kernel32 ExitProcess@4 GetModuleHandleW@4 Sleep@4 GetLastError@0
def user32 RegisterClassExW@4 DefWindowProcW@16 CreateWindowExW@48 DestroyWindow@4 \
    BeginPaint@8 EndPaint@8 GetDC@4 ReleaseDC@8 FillRect@12 SendMessageW@16 EnumWindows@8
def gdi32 GetPixel@12 DeleteObject@4 CreateSolidBrush@4 GdiFlush@0
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_child_paint32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
