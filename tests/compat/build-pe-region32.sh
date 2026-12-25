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
def user32 RegisterClassExA@4 CreateWindowExA@48 DestroyWindow@4 SetWindowRgn@12 GetWindowRgn@8 GetDC@4 ReleaseDC@8 WindowFromDC@4 \
    AreDpiAwarenessContextsEqual@8 GetThreadDpiAwarenessContext@0 SetThreadDpiAwarenessContext@4 IsValidDpiAwarenessContext@4
def gdi32 CreateRectRgn@16 SetRectRgn@20 GetRgnBox@8 DeleteObject@4 CreateRectRgnIndirect@4 CombineRgn@16 \
    OffsetRgn@12 RectInRegion@8 PtInRegion@12 GetRegionData@12 GetRandomRgn@12 CreateICW@16 DeleteDC@4 SetLayout@8
def ntdll RtlInitializeBitMap@12 RtlSetBits@12 RtlClearBits@12 RtlFindClearBitsAndSet@12 RtlCaptureStackBackTrace@16
def ole32 PropVariantCopy@8 PropVariantClear@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_region32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
