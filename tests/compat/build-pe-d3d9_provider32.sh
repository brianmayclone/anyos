#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the PE32 hardware Direct3D 9 probe. It needs a VirGL device and the
# provider from the image, see docs/wxe/directx.md. Expect exit 0.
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
def kernel32 ExitProcess@4 OutputDebugStringA@4 GetTickCount@0 GetModuleHandleW@4
def d3d9 Direct3DCreate9@4
def user32 RegisterClassExW@4 DefWindowProcW@16 CreateWindowExW@48 PeekMessageW@20 DispatchMessageW@4 GetDC@4 ReleaseDC@8
def gdi32 GetPixel@12 SetPixel@16 TextOutW@20 SetTextColor@8 SetBkMode@8
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-sse \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_d3d9_provider32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
