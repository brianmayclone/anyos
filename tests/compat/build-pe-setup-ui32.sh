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
def kernel32 ExitProcess@4 CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4
def gdiplus GdiplusStartup@12 GdipCreateBitmapFromFile@8 GdipCreateHBITMAPFromBitmap@12 GdipDisposeImage@4
def gdi32 CreateCompatibleDC@4 CreateDIBSection@24 CreateBitmap@20 SelectObject@8 GetPixel@12 GdiFlush@0
def msimg32 AlphaBlend@44
def comctl32 ImageList_Create@20 ImageList_Add@12 ImageList_GetImageCount@4
def user32 RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 ValidateRect@8 InvalidateRect@12 \
    GetUpdateRect@12 WaitMessage@0 PostMessageW@16 PeekMessageW@20 DestroyWindow@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_setup_ui32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
